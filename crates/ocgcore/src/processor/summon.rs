//! Ordinary Summon and Set of a monster without tributes.
//!
//! Upstream: `Processors::SummonRule` and `Processors::MonsterSet`, effect-free. An Advance
//! Summon or Set (a monster of level 5 or more) needs tribute selection, which is not ported:
//! those steps panic with `unimplemented!`.

use super::{timing, ChangePosStep, FlipSummonStep, Flow, MonsterSetStep, SummonRuleStep, Unit};
use crate::api::Duel;
use crate::card::CardId;
use crate::effects::CArg;
use crate::field::MZONE;
use crate::ids::EffectId;
use crate::types::constants as c;
use crate::types::Player;

impl Duel {
    /// Upstream: `field::break_effect(clear_sent)`: clears the timing hints and the sent cards,
    /// and files the instant events as used. The queued optional triggers (`MSG_MISSED_EFFECT`)
    /// and the win conditions are not handled here yet (the `Adjust` unit decides wins).
    pub(crate) fn break_effect(&mut self, clear_sent: bool) {
        if clear_sent {
            self.core.chains.just_sent_cards.clear();
        }
        self.core.hint_timing[0] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
        self.core.hint_timing[1] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
        // optional triggers that did not get their window are missed
        let pending = std::mem::take(&mut self.core.triggers.new_ochain);
        for ch in pending {
            let e = ch.triggering_effect;
            let (delay, field_only, is_field, _range, handler) = {
                let d = &self.effects[e.0 as usize];
                (
                    d.flag[0] & crate::chain::eflag::DELAY != 0,
                    d.flag[0] & crate::chain::eflag::FIELD_ONLY != 0,
                    u64::from(d.kind) & c::EFFECT_TYPE_FIELD != 0,
                    u64::from(d.range),
                    self.effect_get_handler(e).expect("a trigger has a handler"),
                )
            };
            if delay {
                self.core.triggers.new_ochain.push(ch);
                continue;
            }
            if field_only
                || !is_field
                || self.effect_in_range_of_chain(e, u64::from(ch.triggering_location))
            {
                let (k, code) = (
                    &self.cards[handler.0 as usize],
                    self.cards[handler.0 as usize].data.code,
                );
                emit!(self, |w| {
                    w.u8(c::MSG_MISSED_EFFECT as u8);
                    k.write_info_location(w);
                    w.u32(code);
                });
            }
        }
        let instant = std::mem::take(&mut self.events.instant_event);
        self.events.used_event.extend(instant);
        self.adjust_instant();
        if !self.field.is_flag(c::DUEL_RELAY) && !self.core.battle.force_turn_end {
            self.win_check();
        }
    }

    /// The tribute part of `SummonRule` step 2 / `MonsterSet` step 2: clears `return_cards`, asks `SelectYesNo` (description 90) when
    /// the Tributes are optional (returns `true`; the caller's next step is step 3) or emplaces a `SelectTribute` over
    /// `get_summon_release_list` (returns `false`).
    #[allow(clippy::too_many_arguments)]
    fn select_tributes(
        &mut self,
        target: CardId,
        player: Player,
        zone: u32,
        min: u32,
        max: u32,
        releasable: u32,
        pos: u32,
        max_allowed: &mut u32,
    ) -> bool {
        self.core.selection.select_cards.clear();
        self.core.selection.release_cards.clear();
        self.core.selection.release_cards_ex.clear();
        self.core.selection.release_cards_ex_oneof.clear();
        let l = self.get_summon_release_list(target, None, false, releasable, pos);
        let rcount = l.rcount;
        self.core.selection.release_cards = l.release;
        self.core.selection.release_cards_ex = l.ex_list;
        self.core.selection.release_cards_ex_oneof = l.oneof;
        if rcount == 0 {
            self.return_cards = super::cards::ReturnCards::default();
            return false;
        }
        let ct = self
            .tofield_count(
                Some(target),
                player.id(),
                MZONE,
                player.id(),
                crate::zones::LOCATION_REASON_TOFIELD,
                zone,
            )
            .0;
        let fcount = self.mzone_limit(
            player.id(),
            player.id(),
            crate::zones::LOCATION_REASON_TOFIELD,
        );
        if min == 0 && ct > 0 && fcount > 0 {
            self.proc.emplace(Unit::SelectYesNo {
                player,
                description: 90,
            });
            *max_allowed = max;
            return true;
        }
        let min = (min as i32).max(-fcount + 1);
        let cancelable = self.core.summoning.summon_cancelable;
        self.proc.emplace(Unit::SelectTribute {
            player,
            cancelable,
            min: min as u8,
            max: max as u8,
            zone,
            target: Some(target),
            toplayer: player.id(),
            must: Vec::new(),
            extra_release_effect: None,
        });
        false
    }

    /// Step 3 of `SummonRule` / `MonsterSet`: the answer of the optional-Tribute question.
    fn optional_tributes_answer(
        &mut self,
        target: CardId,
        player: Player,
        zone: u32,
        max_allowed: u32,
    ) {
        if self.returns_i32() != 0 {
            self.return_cards = super::cards::ReturnCards::default();
        } else {
            let cancelable = self.core.summoning.summon_cancelable;
            self.proc.emplace(Unit::SelectTribute {
                player,
                cancelable,
                min: 1,
                max: max_allowed as u8,
                zone,
                target: Some(target),
                toplayer: player.id(),
                must: Vec::new(),
                extra_release_effect: None,
            });
        }
    }

    /// The count options of a Normal Summon / Set once its procedure (`proc_effect`) is known (step 1 of `SummonRule` /
    /// `MonsterSet`): the ordinary count (`None`) while summons are left, then each `extras` effect
    /// (`EFFECT_EXTRA_SUMMON_COUNT` / `EFFECT_EXTRA_SET_COUNT`) whose zone and Tributes allow it. Shared with the hand
    /// place query.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn summon_count_choices(
        &mut self,
        target: CardId,
        player: Player,
        ignore_count: bool,
        proc_effect: Option<EffectId>,
        extras: Vec<EffectId>,
        zone: u32,
        min_tribute: u32,
        set: bool,
    ) -> Vec<Option<EffectId>> {
        let p = usize::from(player.id());
        let mut choices = Vec::new();
        if ignore_count || self.core.summoning.summon_count[p] < self.summon_count_limit(p as u8) {
            choices.push(None);
        }
        if ignore_count || self.core.summoning.extra_summon[p] {
            return choices;
        }
        for peff in extras {
            let (mut new_min, mut new_zone, releasable) =
                self.extra_summon_params(peff, target, 0x1f_001f);
            if let Some(pe) = proc_effect {
                let d = &self.effects[pe.0 as usize];
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0 {
                    new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                }
            }
            new_zone &= zone;
            if let Some(pe) = proc_effect {
                new_min = new_min.max(min_tribute);
                if !self.card_is_summonable(target, pe, new_min, new_zone, releasable, Some(peff)) {
                    continue;
                }
            } else {
                let (mut min, mut max) = if set {
                    self.set_tribute_count(target)
                } else {
                    self.tribute_count(target)
                };
                if !self.player_can_summon_card(0x0100_0000, player.id(), target, player.id(), set)
                {
                    max = 0;
                }
                min = min.max(min_tribute);
                if max < min {
                    continue;
                }
                min = min.max(new_min);
                let pos = if set {
                    c::POS_FACEDOWN_DEFENSE
                } else {
                    c::POS_FACEUP
                } as u32;
                if !self.check_tribute(target, player, min, max, new_zone, releasable, pos) {
                    continue;
                }
            }
            choices.push(Some(peff));
        }
        choices
    }

    /// Upstream: `card::is_summonable`: the procedure's condition, called as `(e, c, min_tribute, zone, releasable, exeffect)`.
    pub(crate) fn card_is_summonable(
        &mut self,
        card: CardId,
        proc: EffectId,
        min_tribute: u32,
        zone: u32,
        releasable: u32,
        exeffect: Option<EffectId>,
    ) -> bool {
        let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
        self.core.reason_effect = Some(proc);
        self.core.reason_player = self.cards[card.0 as usize]
            .controller
            .map_or(crate::chain::PLAYER_NONE, Player::id);
        let condition = self.effects[proc.0 as usize].condition;
        let args = [
            CArg::Effect(Some(proc)),
            CArg::Card(card),
            CArg::Int(i64::from(min_tribute)),
            CArg::Int(i64::from(zone)),
            CArg::Int(i64::from(releasable)),
            CArg::Effect(exeffect),
        ];
        let result = self.check_condition_args(condition, &args);
        self.core.reason_effect = oreason;
        self.core.reason_player = op;
        result
    }

    /// The `(min_tribute, zone, releasable)` an `EFFECT_EXTRA_SUMMON_COUNT` / `EFFECT_EXTRA_SET_COUNT` effect's value returns
    /// (`default_zone` when it omits one; a negative third value is subtracted from the default release mask).
    pub(crate) fn extra_summon_params(
        &mut self,
        peff: EffectId,
        card: CardId,
        default_zone: u32,
    ) -> (u32, u32, u32) {
        let rv = self.effect_get_values(peff, Some(card), &[]);
        let min = rv.first().map_or(0, |&v| u32::from(v as u8));
        let zone = rv.get(1).map_or(default_zone, |&v| v as u32);
        let mut releasable = 0xff_00ffu32;
        if let Some(&r) = rv.get(2) {
            releasable = if r < 0 {
                releasable.wrapping_add(r as i32 as u32)
            } else {
                r as u32
            };
        }
        (min, zone, releasable)
    }

    /// Upstream: `card::check_summon_procedure`. A card with `EFFECT_EXTRA_SUMMON_COUNT` after the summon count is used up is refused.
    pub(crate) fn card_check_summon_procedure(
        &mut self,
        card: CardId,
        peffect: EffectId,
        player: Player,
        ignore_count: bool,
        min_tribute: u32,
        zone: u32,
    ) -> bool {
        let p = player.id();
        if !self.effect_check_count_limit(peffect, p) {
            return false;
        }
        let d = &self.effects[peffect.0 as usize];
        let toplayer = if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0
        {
            1 - p
        } else {
            p
        };
        let value = self.effect_get_value(peffect, Some(card), &[]) as u32;
        if !self.player_can_summon_card(value, p, card, toplayer, false) {
            return false;
        }
        if self.check_unique_onfield(card, toplayer, c::LOCATION_MZONE as u32, None) {
            return false;
        }
        if !ignore_count
            && !self.core.summoning.extra_summon[usize::from(p)]
            && self.core.summoning.summon_count[usize::from(p)] >= self.summon_count_limit(p)
        {
            for peff in self.card_filter_effect(card, c::EFFECT_EXTRA_SUMMON_COUNT as u32, true) {
                let (mut new_min, mut new_zone, releasable) =
                    self.extra_summon_params(peff, card, 0x1f_001f);
                new_min = new_min.max(min_tribute);
                let d = &self.effects[peffect.0 as usize];
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0 {
                    new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                }
                new_zone &= zone;
                if self.card_is_summonable(card, peffect, new_min, new_zone, releasable, Some(peff))
                {
                    return true;
                }
            }
            return false;
        }
        self.card_is_summonable(card, peffect, min_tribute, zone, 0xff_00ff, None)
    }

    /// Upstream: `card::filter_summon_procedure`: the summon procedures usable now, and the verdict on the
    /// ordinary Summon (`1` possible, `0` not, `-1` replaced by a limiting procedure, `-2` no limiting procedure fits).
    pub(crate) fn card_filter_summon_procedure(
        &mut self,
        card: CardId,
        player: Player,
        ignore_count: bool,
        min_tribute: u32,
        zone: u32,
    ) -> (i32, Vec<EffectId>) {
        let limits = self.card_filter_effect(card, c::EFFECT_LIMIT_SUMMON_PROC as u32, true);
        if !limits.is_empty() {
            let mut procs = Vec::new();
            for e in limits {
                if self.card_check_summon_procedure(
                    card,
                    e,
                    player,
                    ignore_count,
                    min_tribute,
                    zone,
                ) {
                    procs.push(e);
                }
            }
            return (if procs.is_empty() { -2 } else { -1 }, procs);
        }
        let mut procs = Vec::new();
        for e in self.card_filter_effect(card, c::EFFECT_SUMMON_PROC as u32, true) {
            if self.card_check_summon_procedure(card, e, player, ignore_count, min_tribute, zone) {
                procs.push(e);
            }
        }
        let p = player.id();
        // the ordinary Summon
        if !self.player_can_summon_card(0, p, card, p, false) {
            return (0, procs);
        }
        if self.check_unique_onfield(card, p, c::LOCATION_MZONE as u32, None) {
            return (0, procs);
        }
        let (mut min, mut max) = self.tribute_count(card);
        if !self.player_can_summon_card(0x0100_0000, p, card, p, false) {
            max = 0;
        }
        min = min.max(min_tribute);
        if max < min {
            return (0, procs);
        }
        if !ignore_count
            && !self.core.summoning.extra_summon[usize::from(p)]
            && self.core.summoning.summon_count[usize::from(p)] >= self.summon_count_limit(p)
        {
            for peff in self.card_filter_effect(card, c::EFFECT_EXTRA_SUMMON_COUNT as u32, true) {
                let (mut new_min, mut new_zone, releasable) =
                    self.extra_summon_params(peff, card, 0x1f);
                new_min = new_min.max(min);
                new_zone &= zone;
                if self.check_tribute(
                    card,
                    player,
                    new_min,
                    max,
                    new_zone,
                    releasable,
                    c::POS_FACEUP as u32,
                ) {
                    return (1, procs);
                }
            }
            return (0, procs);
        }
        (
            i32::from(self.check_tribute(
                card,
                player,
                min,
                max,
                zone,
                0xff_00ff,
                c::POS_FACEUP as u32,
            )),
            procs,
        )
    }

    /// Upstream: `card::get_set_tribute_count`: the `(min, max)` Tributes of an ordinary Set, after `EFFECT_DECREASE_TRIBUTE_SET`.
    pub(crate) fn set_tribute_count(&mut self, card: CardId) -> (u32, u32) {
        let level = self.card_get_level(card);
        if level < 5 {
            return (0, 0);
        }
        let (mut min, mut max): (i32, i32) = if level < 7 { (1, 1) } else { (2, 2) };
        if let Some(&e) = self
            .card_filter_effect(card, c::EFFECT_DECREASE_TRIBUTE_SET as u32, true)
            .last()
        {
            let dec = self.effect_get_value(e, Some(card), &[]) as i32;
            min -= dec & 0xffff;
            max -= dec >> 16;
        }
        min = min.max(0);
        max = max.max(min);
        (min as u32, max as u32)
    }

    /// Upstream: `card::check_set_procedure`. A card with `EFFECT_EXTRA_SET_COUNT` after the summon count is used up is tried with each such effect.
    pub(crate) fn card_check_set_procedure(
        &mut self,
        card: CardId,
        peffect: EffectId,
        player: Player,
        ignore_count: bool,
        min_tribute: u32,
        zone: u32,
    ) -> bool {
        let p = player.id();
        if !self.effect_check_count_limit(peffect, p) {
            return false;
        }
        let d = &self.effects[peffect.0 as usize];
        let toplayer = if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0
        {
            1 - p
        } else {
            p
        };
        let value = self.effect_get_value(peffect, Some(card), &[]) as u32;
        if !self.player_can_summon_card(value, p, card, toplayer, true) {
            return false;
        }
        if !ignore_count
            && !self.core.summoning.extra_summon[usize::from(p)]
            && self.core.summoning.summon_count[usize::from(p)] >= self.summon_count_limit(p)
        {
            for peff in self.card_filter_effect(card, c::EFFECT_EXTRA_SET_COUNT as u32, true) {
                let (mut new_min, mut new_zone, releasable) =
                    self.extra_summon_params(peff, card, 0x1f_001f);
                let d = &self.effects[peffect.0 as usize];
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0 {
                    new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                }
                new_min = new_min.max(min_tribute);
                new_zone &= zone;
                if self.card_is_summonable(card, peffect, new_min, new_zone, releasable, Some(peff))
                {
                    return true;
                }
            }
            return false;
        }
        self.card_is_summonable(card, peffect, min_tribute, zone, 0xff_00ff, None)
    }

    /// Upstream: `card::filter_set_procedure`: the Set procedures usable now, and the verdict on the ordinary Set
    /// (`1` possible, `0` not, `-1` replaced by a limiting procedure, `-2` no limiting procedure fits).
    pub(crate) fn card_filter_set_procedure(
        &mut self,
        card: CardId,
        player: Player,
        ignore_count: bool,
        min_tribute: u32,
        zone: u32,
    ) -> (i32, Vec<EffectId>) {
        let limits = self.card_filter_effect(card, c::EFFECT_LIMIT_SET_PROC as u32, true);
        let mut procs = Vec::new();
        if !limits.is_empty() {
            for e in limits {
                if self.card_check_set_procedure(card, e, player, ignore_count, min_tribute, zone) {
                    procs.push(e);
                }
            }
            return (if procs.is_empty() { -2 } else { -1 }, procs);
        }
        for e in self.card_filter_effect(card, c::EFFECT_SET_PROC as u32, true) {
            if self.card_check_set_procedure(card, e, player, ignore_count, min_tribute, zone) {
                procs.push(e);
            }
        }
        let p = player.id();
        // the ordinary Set
        if !self.player_can_summon_card(0, p, card, p, true) {
            return (0, procs);
        }
        let (mut min, mut max) = self.set_tribute_count(card);
        if !self.player_can_summon_card(0x0100_0000, p, card, p, true) {
            max = 0;
        }
        min = min.max(min_tribute);
        if max < min {
            return (0, procs);
        }
        if !ignore_count
            && !self.core.summoning.extra_summon[usize::from(p)]
            && self.core.summoning.summon_count[usize::from(p)] >= self.summon_count_limit(p)
        {
            for peff in self.card_filter_effect(card, c::EFFECT_EXTRA_SET_COUNT as u32, true) {
                let (mut new_min, mut new_zone, releasable) =
                    self.extra_summon_params(peff, card, 0x1f);
                new_min = new_min.max(min);
                new_zone &= zone;
                if self.check_tribute(
                    card,
                    player,
                    new_min,
                    max,
                    new_zone,
                    releasable,
                    c::POS_FACEDOWN_DEFENSE as u32,
                ) {
                    return (1, procs);
                }
            }
            return (0, procs);
        }
        (
            i32::from(self.check_tribute(
                card,
                player,
                min,
                max,
                zone,
                0xff_00ff,
                c::POS_FACEDOWN_DEFENSE as u32,
            )),
            procs,
        )
    }

    /// Upstream: `card::is_setable_mzone`: an ordinary Set, or one by `peffect` when given.
    pub(crate) fn card_is_setable_mzone(
        &mut self,
        card: CardId,
        player: Player,
        ignore_count: bool,
        peffect: Option<EffectId>,
        min_tribute: u32,
        zone: u32,
    ) -> bool {
        let min_tribute = min_tribute & 0xff;
        if !self.is_summonable_card(card) {
            return false;
        }
        if let Some(re) = self.core.reason_effect {
            if self.effects[re.0 as usize].handler == Some(card) {
                self.effects[re.0 as usize].status |= c::EFFECT_STATUS_SUMMON_SELF as u16;
            }
        }
        if self.cards[card.0 as usize].location == MZONE {
            return false;
        }
        if self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        if self
            .card_is_affected_by_effect(card, c::EFFECT_CANNOT_MSET as u32)
            .is_some()
        {
            return false;
        }
        let p = usize::from(player.id());
        if !ignore_count
            && (self.core.summoning.extra_summon[p]
                || self
                    .card_is_affected_by_effect(card, c::EFFECT_EXTRA_SET_COUNT as u32)
                    .is_none())
            && self.core.summoning.summon_count[p] >= self.summon_count_limit(p as u8)
        {
            return false;
        }
        if !self.check_cost_condition(card, c::EFFECT_MSET_COST as u32, player.id()) {
            return false;
        }
        let (res, procs) =
            self.card_filter_set_procedure(card, player, ignore_count, min_tribute, zone);
        if let Some(pe) = peffect {
            return res >= 0
                && self.card_check_set_procedure(
                    card,
                    pe,
                    player,
                    ignore_count,
                    min_tribute,
                    zone,
                );
        }
        !procs.is_empty() || (res != 0 && res != -2)
    }

    /// The parameters `SummonRule` pushes before a procedure's target and operation.
    fn summon_procedure_params(
        &mut self,
        target: CardId,
        min_tribute: u32,
        zone: u32,
        pextra: Option<EffectId>,
    ) -> Vec<super::ProcParam> {
        let releasable = pextra.map_or(0xff_00ff, |pe| {
            self.extra_summon_params(pe, target, 0x1f_001f).2
        });
        vec![
            super::ProcParam::Card(target),
            super::ProcParam::Int(i64::from(min_tribute)),
            super::ProcParam::Int(i64::from(zone)),
            super::ProcParam::Int(i64::from(releasable)),
            super::ProcParam::Effect(pextra),
        ]
    }

    /// End of `SummonRule` step 0: a Summon started inside another one (`core.summoning.summon_depth != 0`) cannot be cancelled.
    fn summon_depth_enter(&mut self) {
        if self.core.summoning.summon_depth != 0 {
            self.core.summoning.summon_cancelable = false;
        }
        self.core.summoning.summon_depth += 1;
    }

    /// Upstream: `field::process(Processors::SummonRule&)`.
    pub(super) fn summon_rule(
        &mut self,
        player: Player,
        target: CardId,
        zone_arg: &mut u32,
        ignore_count: bool,
        proc_effect: &mut Option<EffectId>,
        min_arg: &mut u32,
        extra: &mut Option<EffectId>,
        max_allowed: &mut u32,
        state: SummonRuleStep,
    ) -> Flow {
        let p = usize::from(player.id());
        // upstream reads `arg.zone` / `arg.min_tribute` once per call, so step 2's update is seen from the next step on
        let (zone, min_tribute) = (*zone_arg, *min_arg);
        match state {
            SummonRuleStep::Check => {
                if !self.is_summonable_card(target) {
                    return Flow::Done;
                }
                if self.check_unique_onfield(target, player.id(), c::LOCATION_MZONE as u32, None) {
                    return Flow::Done;
                }
                if self
                    .card_is_affected_by_effect(target, c::EFFECT_CANNOT_SUMMON as u32)
                    .is_some()
                {
                    return Flow::Done;
                }
                if self.cards[target.0 as usize].location == MZONE {
                    // a Gemini summon: no procedure, the card is already on the field
                    if self.cards[target.0 as usize].position & c::POS_FACEDOWN as u32 != 0 {
                        return Flow::Done;
                    }
                    let extra_count = self
                        .card_is_affected_by_effect(target, c::EFFECT_EXTRA_SUMMON_COUNT as u32)
                        .is_some();
                    if !ignore_count
                        && (self.core.summoning.extra_summon[p] || !extra_count)
                        && self.core.summoning.summon_count[p] >= self.summon_count_limit(p as u8)
                    {
                        return Flow::Done;
                    }
                    if self
                        .card_is_affected_by_effect(target, c::EFFECT_GEMINI_SUMMONABLE as u32)
                        .is_none()
                        || self
                            .card_is_affected_by_effect(target, c::EFFECT_GEMINI_STATUS as u32)
                            .is_some()
                    {
                        return Flow::Done;
                    }
                    if !self.player_can_summon_card(
                        0x1200_0000,
                        player.id(),
                        target,
                        player.id(),
                        false,
                    ) {
                        return Flow::Done;
                    }
                    self.cards[target.0 as usize].material_cards.clear();
                    self.summon_depth_enter();
                    return Flow::Next;
                }
                let (res, eset) = self.card_filter_summon_procedure(
                    target,
                    player,
                    ignore_count,
                    min_tribute,
                    zone,
                );
                if let Some(pe) = *proc_effect {
                    if res < 0
                        || !self.card_check_summon_procedure(
                            target,
                            pe,
                            player,
                            ignore_count,
                            min_tribute,
                            zone,
                        )
                    {
                        return Flow::Done;
                    }
                } else {
                    if res == -2 {
                        return Flow::Done;
                    }
                    self.core.summoning.summon_choices.clear();
                    self.core.selection.select_options.clear();
                    if res > 0 {
                        self.core.summoning.summon_choices.push(None);
                        self.core.selection.select_options.push(1);
                    }
                    for peff in eset {
                        self.core.summoning.summon_choices.push(Some(peff));
                        self.core
                            .selection
                            .select_options
                            .push(self.effects[peff.0 as usize].description);
                    }
                    if self.core.selection.select_options.is_empty() {
                        return Flow::Done;
                    }
                    if self.core.selection.select_options.len() == 1 {
                        self.set_returns_i32(0);
                    } else {
                        self.proc.emplace(Unit::SelectOption { player });
                    }
                }
                self.cards[target.0 as usize].material_cards.clear();
                self.summon_depth_enter();
                Flow::Next
            }
            SummonRuleStep::Extras => {
                let extras =
                    self.card_filter_effect(target, c::EFFECT_EXTRA_SUMMON_COUNT as u32, true);
                if self.cards[target.0 as usize].location == MZONE {
                    *extra = if !ignore_count && !self.core.summoning.extra_summon[p] {
                        extras.first().copied()
                    } else {
                        None
                    };
                    return Flow::goto(SummonRuleStep::Pay);
                }
                if proc_effect.is_none() {
                    let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                    *proc_effect = *self
                        .core
                        .summoning
                        .summon_choices
                        .get(choice)
                        .expect("the selected option names an ordinary Summon or a procedure");
                }
                let choices = self.summon_count_choices(
                    target,
                    player,
                    ignore_count,
                    *proc_effect,
                    extras,
                    zone,
                    min_tribute,
                    false,
                );
                self.core.selection.select_options = choices
                    .iter()
                    .map(|ch| ch.map_or(1, |e| self.effects[e.0 as usize].description))
                    .collect();
                self.core.summoning.summon_choices = choices;
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            SummonRuleStep::Choice => {
                let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let pextra = *self
                    .core
                    .summoning
                    .summon_choices
                    .get(choice)
                    .expect("the selected option names the ordinary count or an extra effect");
                *extra = pextra;
                let mut releasable = 0xff_00ffu32;
                if let Some(pe) = pextra {
                    let (new_min, mut new_zone, rel) =
                        self.extra_summon_params(pe, target, 0x1f_001f);
                    releasable = rel;
                    if min_tribute < new_min {
                        *min_arg = new_min;
                    }
                    if let Some(pr) = *proc_effect {
                        let d = &self.effects[pr.0 as usize];
                        if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0
                        {
                            new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                        }
                    }
                    *zone_arg &= new_zone;
                }
                if proc_effect.is_some() {
                    return Flow::goto(SummonRuleStep::Procedure);
                }
                self.core.summoning.tributes.clear();
                let (mut min, mut max) = self.tribute_count(target);
                if !self.player_can_summon_card(
                    0x0100_0000,
                    player.id(),
                    target,
                    player.id(),
                    false,
                ) {
                    max = 0;
                }
                min = min.max(min_tribute);
                if max == 0 {
                    self.return_cards = super::cards::ReturnCards::default();
                    return Flow::goto(SummonRuleStep::Pay);
                }
                if self.select_tributes(
                    target,
                    player,
                    zone,
                    min,
                    max,
                    releasable,
                    c::POS_FACEUP as u32,
                    max_allowed,
                ) {
                    return Flow::Next;
                }
                Flow::goto(SummonRuleStep::Pay)
            }
            SummonRuleStep::Tributes => {
                self.optional_tributes_answer(target, player, zone, *max_allowed);
                Flow::goto(SummonRuleStep::Pay)
            }
            SummonRuleStep::Procedure => {
                let pe = proc_effect.expect("step 4 runs for a procedure");
                self.set_returns_i32(1);
                if self.effects[pe.0 as usize].target != 0 {
                    self.core.proc_params =
                        self.summon_procedure_params(target, min_tribute, zone, *extra);
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteTarget {
                        effect: pe,
                        player: player.id(),
                    });
                }
                Flow::Next
            }
            SummonRuleStep::Pay => {
                let gemini = self.cards[target.0 as usize].location == MZONE;
                if gemini {
                    // nothing to pay or release
                } else if proc_effect.is_some() {
                    if self.returns_i32() == 0 {
                        self.core.summoning.summon_depth -= 1;
                        return Flow::Done;
                    }
                } else {
                    if self.return_cards.canceled {
                        self.core.summoning.summon_depth -= 1;
                        return Flow::Done;
                    }
                    self.core.summoning.tributes = self.return_cards.list.clone();
                }
                self.core.summoning.summon_cost_effects =
                    self.card_filter_effect(target, c::EFFECT_SUMMON_COST as u32, true);
                for e in self.core.summoning.summon_cost_effects.clone() {
                    if self.effects[e.0 as usize].operation != 0 {
                        self.events
                            .sub_solving_event
                            .push(crate::chain::TEvent::default());
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: e,
                            player: player.id(),
                        });
                    }
                }
                if gemini {
                    Flow::goto(SummonRuleStep::Gemini)
                } else if proc_effect.is_some() {
                    Flow::goto(SummonRuleStep::Run)
                } else {
                    Flow::Next
                }
            }
            SummonRuleStep::Gemini => {
                // the Gemini summon: the monster stays where it is and gains the Gemini status
                self.core.summoning.summon_depth -= 1;
                if self.core.summoning.summon_depth != 0 {
                    return Flow::Done;
                }
                self.card_enable_field_effect(target, false);
                let seq = self.cards[target.0 as usize].sequence;
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_location = MZONE;
                    k.summon_pzone = false;
                    k.summon_sequence = u32::from(seq);
                    k.summon_type |= 0x1000_0000; // SUMMON_TYPE_NORMAL
                    k.reason_effect = None;
                    k.reason_player = player.id();
                }
                self.card_enable_gemini_state(target);
                Flow::Next
            }
            SummonRuleStep::Count => {
                if ignore_count {
                    return Flow::Next;
                }
                match *extra {
                    None => self.core.summoning.summon_count[p] += 1,
                    Some(pextra) => {
                        self.core.summoning.extra_summon[p] = true;
                        if let Some(handler) = self.effect_get_handler(pextra) {
                            let code = self.cards[handler.0 as usize].data.code;
                            emit!(self, |w| {
                                w.u8(c::MSG_HINT as u8)
                                    .u8(c::HINT_CARD as u8)
                                    .u8(0)
                                    .u64(u64::from(code));
                            });
                        }
                        if self.effects[pextra.0 as usize].operation != 0 {
                            self.core.proc_params = vec![super::ProcParam::Card(target)];
                            self.events
                                .sub_solving_event
                                .push(crate::chain::TEvent::default());
                            self.proc.emplace(Unit::ExecuteOperation {
                                effect: pextra,
                                player: player.id(),
                            });
                        }
                    }
                }
                Flow::Next
            }
            SummonRuleStep::Window => {
                if self.core.chains.current_chain.is_empty() {
                    if self
                        .card_is_affected_by_effect(target, c::EFFECT_CANNOT_DISABLE_SUMMON as u32)
                        .is_some()
                    {
                        return Flow::goto(SummonRuleStep::Oath);
                    }
                    Flow::Next
                } else {
                    Flow::goto(SummonRuleStep::Oath)
                }
            }
            SummonRuleStep::Release => {
                let tributes = std::mem::take(&mut self.core.summoning.tributes);
                self.spend_decrease_tribute(target, tributes.len());
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_location = crate::field::HAND;
                    k.summon_pzone = false;
                    k.summon_type = 0x1000_0000; // SUMMON_TYPE_NORMAL
                }
                if !tributes.is_empty() {
                    for &t in &tributes {
                        self.cards[t.0 as usize].reason_card = Some(target);
                    }
                    self.card_set_material(target, tributes.clone());
                    self.release(
                        tributes,
                        None,
                        (c::REASON_SUMMON | c::REASON_MATERIAL) as u32,
                        Some(player),
                    );
                    self.cards[target.0 as usize].summon_type |= 0x0100_0000; // SUMMON_TYPE_ADVANCE
                    self.adjust_all();
                }
                self.cards[target.0 as usize].reason_effect = None;
                self.cards[target.0 as usize].reason_player = player.id();
                Flow::goto(SummonRuleStep::Depth)
            }
            SummonRuleStep::Run => {
                let pe = proc_effect.expect("step 7 runs for a procedure");
                let value = self.effect_get_value(pe, Some(target), &[]) as u32;
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_location = crate::field::HAND;
                    k.summon_pzone = false;
                    k.summon_type = (value & 0x0fff_ffff) | 0x1000_0000;
                    k.reason_effect = Some(pe);
                    k.reason_player = player.id();
                }
                self.set_returns_i32(1);
                if self.effects[pe.0 as usize].operation != 0 {
                    self.core.proc_params =
                        self.summon_procedure_params(target, min_tribute, zone, *extra);
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: pe,
                        player: player.id(),
                    });
                }
                self.effect_dec_count(pe, player.id());
                Flow::Next
            }
            SummonRuleStep::Depth => {
                self.core.summoning.summon_depth -= 1;
                if self.core.summoning.summon_depth != 0 {
                    return Flow::Done;
                }
                self.break_effect(true);
                if ignore_count {
                    return Flow::Next;
                }
                match *extra {
                    None => self.core.summoning.summon_count[p] += 1,
                    Some(pextra) => {
                        self.core.summoning.extra_summon[p] = true;
                        if let Some(handler) = self.effect_get_handler(pextra) {
                            let code = self.cards[handler.0 as usize].data.code;
                            emit!(self, |w| {
                                w.u8(c::MSG_HINT as u8)
                                    .u8(c::HINT_CARD as u8)
                                    .u8(0)
                                    .u64(u64::from(code));
                            });
                        }
                        if self.effects[pextra.0 as usize].operation != 0 {
                            self.core.proc_params = vec![super::ProcParam::Card(target)];
                            self.events
                                .sub_solving_event
                                .push(crate::chain::TEvent::default());
                            self.proc.emplace(Unit::ExecuteOperation {
                                effect: pextra,
                                player: player.id(),
                            });
                        }
                    }
                }
                Flow::Next
            }
            SummonRuleStep::Position => {
                let mut positions = if self.field.is_flag(c::DUEL_NORMAL_SUMMON_FACEUP_DEF)
                    || !self
                        .filter_player_effect(player.id(), c::EFFECT_NORMAL_SUMMON_FACEUP_DEFENSE)
                        .is_empty()
                    || !self
                        .filter_player_effect(player.id(), c::EFFECT_DEVINE_LIGHT)
                        .is_empty()
                {
                    c::POS_FACEUP as u32
                } else {
                    c::POS_FACEUP_ATTACK as u32
                };
                let mut targetplayer = player;
                if let Some(pe) = *proc_effect {
                    let d = &self.effects[pe.0 as usize];
                    if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                        positions = u32::from(d.s_range) & c::POS_FACEUP as u32;
                        if d.o_range != 0 {
                            targetplayer =
                                Player::from_id(1 - player.id()).expect("a player id is 0 or 1");
                        }
                    }
                }
                self.card_enable_field_effect(target, false);
                self.move_to_field_reason(
                    target,
                    player,
                    targetplayer,
                    MZONE,
                    positions,
                    zone,
                    crate::zones::LOCATION_REASON_SUMMON,
                );
                Flow::goto(SummonRuleStep::Control)
            }
            SummonRuleStep::Control => {
                if let Some(controller) = self.cards[target.0 as usize].controller {
                    self.set_control(target, controller.id(), 0, 0);
                }
                self.core.phase_action = true;
                // upstream sets `summon.location = MZONE` and `summon.sequence` only in the Gemini step (10), which this path skips
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.counts.activity[p][super::ACT_SUMMON] += 1;
                    self.core.counts.activity[p][super::ACT_NORMALSUMMON] += 1;
                    self.check_card_counter(target, 1, p as u8);
                    self.check_card_counter(target, 2, p as u8);
                }
                let card = &mut self.cards[target.0 as usize];
                card.reason = c::REASON_SUMMON as u32;
                card.summon_player = Some(player);
                let card = &self.cards[target.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_SUMMONING as u8).u32(card.data.code);
                    card.write_info_location_summon(w);
                    card.write_summoner(w);
                });
                let materials = self.cards[target.0 as usize].material_cards.clone();
                if !materials.is_empty() {
                    for &m in &materials {
                        self.raise_single_event(
                            m,
                            None,
                            c::EVENT_BE_PRE_MATERIAL as u32,
                            *proc_effect,
                            c::REASON_SUMMON as u32,
                            player.id(),
                            player.id(),
                            0,
                        );
                    }
                    self.raise_event_cards(
                        Some(materials),
                        c::EVENT_BE_PRE_MATERIAL as u32,
                        *proc_effect,
                        c::REASON_SUMMON as u32,
                        player.id(),
                        player.id(),
                        0,
                    );
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SummonRuleStep::Summoning => {
                let card = &mut self.cards[target.0 as usize];
                card.status |= c::STATUS_SUMMONING as u32;
                card.status &= !(c::STATUS_SUMMON_DISABLED as u32);
                self.raise_event(
                    Some(target),
                    c::EVENT_SUMMON as u32,
                    *proc_effect,
                    0,
                    player.id(),
                    player.id(),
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
            SummonRuleStep::Negated => {
                if self.cards[target.0 as usize].status & c::STATUS_SUMMONING as u32 != 0 {
                    return Flow::goto(SummonRuleStep::Oath); // still summoning: nothing negated it
                }
                // negated (`Duel.NegateSummon`): the monster goes to the Graveyard
                if let Some(pe) = *proc_effect {
                    if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                        self.remove_oath_effect(pe);
                        self.dec_oath_procedure_count(pe, player.id());
                    }
                }
                for e in self.core.summoning.summon_cost_effects.clone() {
                    self.remove_oath_effect(e);
                }
                if self.cards[target.0 as usize].location == MZONE {
                    self.send_to_grave(
                        vec![target],
                        c::REASON_RULE as u32,
                        Some(player),
                        Some(player),
                    );
                }
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Done
            }
            SummonRuleStep::Oath => {
                if let Some(pe) = *proc_effect {
                    self.release_oath_relation(pe);
                }
                for e in std::mem::take(&mut self.core.summoning.summon_cost_effects) {
                    self.release_oath_relation(e);
                }
                let card = &mut self.cards[target.0 as usize];
                card.status &= !(c::STATUS_SUMMONING as u32);
                card.status |= c::STATUS_SUMMON_TURN as u32;
                self.card_enable_field_effect(target, true);
                Flow::Next
            }
            SummonRuleStep::Summoned => {
                emit!(self, |w| {
                    w.u8(c::MSG_SUMMONED as u8);
                });
                self.adjust_instant();
                let materials = self.cards[target.0 as usize].material_cards.clone();
                if !materials.is_empty() {
                    for &m in &materials {
                        self.raise_single_event(
                            m,
                            None,
                            c::EVENT_BE_MATERIAL as u32,
                            *proc_effect,
                            c::REASON_SUMMON as u32,
                            player.id(),
                            player.id(),
                            0,
                        );
                    }
                    self.raise_event_cards(
                        Some(materials),
                        c::EVENT_BE_MATERIAL as u32,
                        *proc_effect,
                        c::REASON_SUMMON as u32,
                        player.id(),
                        player.id(),
                        0,
                    );
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SummonRuleStep::Counter => {
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.counts.activity[p][super::ACT_SUMMON] += 1;
                    self.core.counts.activity[p][super::ACT_NORMALSUMMON] += 1;
                    self.check_card_counter(target, 1, p as u8);
                    self.check_card_counter(target, 2, p as u8);
                }
                self.raise_single_event(
                    target,
                    None,
                    c::EVENT_SUMMON_SUCCESS as u32,
                    *proc_effect,
                    0,
                    player.id(),
                    player.id(),
                    0,
                );
                self.process_single_event();
                self.raise_event(
                    Some(target),
                    c::EVENT_SUMMON_SUCCESS as u32,
                    *proc_effect,
                    0,
                    player.id(),
                    player.id(),
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[p] |= timing::SUMMON;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
            SummonRuleStep::Finish => Flow::Next, // steps that only look at effects
        }
    }

    /// Upstream: `field::process(Processors::MonsterSet&)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn monster_set(
        &mut self,
        player: Player,
        target: CardId,
        zone_arg: &mut u32,
        ignore_count: bool,
        proc_effect: &mut Option<EffectId>,
        min_arg: &mut u32,
        extra: &mut Option<EffectId>,
        max_allowed: &mut u32,
        state: MonsterSetStep,
    ) -> Flow {
        let p = usize::from(player.id());
        // upstream reads `arg.zone` / `arg.min_tribute` once per call, so step 2's update is seen from the next step on
        let (zone, min_tribute) = (*zone_arg, *min_arg);
        match state {
            MonsterSetStep::Check => {
                if self
                    .card_is_affected_by_effect(target, c::EFFECT_UNSUMMONABLE_CARD as u32)
                    .is_some()
                {
                    return Flow::Done;
                }
                let card = &self.cards[target.0 as usize];
                if card.location != crate::field::HAND
                    || u64::from(card.data.card_type) & c::TYPE_MONSTER == 0
                {
                    return Flow::Done;
                }
                if self
                    .card_is_affected_by_effect(target, c::EFFECT_CANNOT_MSET as u32)
                    .is_some()
                {
                    return Flow::Done;
                }
                let (res, eset) =
                    self.card_filter_set_procedure(target, player, ignore_count, min_tribute, zone);
                if let Some(pe) = *proc_effect {
                    if res < 0
                        || !self.card_check_set_procedure(
                            target,
                            pe,
                            player,
                            ignore_count,
                            min_tribute,
                            zone,
                        )
                    {
                        return Flow::Done;
                    }
                } else {
                    if res == -2 {
                        return Flow::Done;
                    }
                    self.core.summoning.summon_choices.clear();
                    self.core.selection.select_options.clear();
                    if res > 0 {
                        self.core.summoning.summon_choices.push(None);
                        self.core.selection.select_options.push(1);
                    }
                    for peff in eset {
                        self.core.summoning.summon_choices.push(Some(peff));
                        self.core
                            .selection
                            .select_options
                            .push(self.effects[peff.0 as usize].description);
                    }
                    if self.core.selection.select_options.len() == 1 {
                        self.set_returns_i32(0);
                    } else {
                        self.proc.emplace(Unit::SelectOption { player });
                    }
                }
                self.cards[target.0 as usize].material_cards.clear();
                Flow::Next
            }
            MonsterSetStep::Extras => {
                let extras =
                    self.card_filter_effect(target, c::EFFECT_EXTRA_SET_COUNT as u32, true);
                if proc_effect.is_none() {
                    let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                    *proc_effect = *self
                        .core
                        .summoning
                        .summon_choices
                        .get(choice)
                        .expect("the selected option names an ordinary Set or a procedure");
                }
                let choices = self.summon_count_choices(
                    target,
                    player,
                    ignore_count,
                    *proc_effect,
                    extras,
                    zone,
                    min_tribute,
                    true,
                );
                self.core.selection.select_options = choices
                    .iter()
                    .map(|ch| ch.map_or(1, |e| self.effects[e.0 as usize].description))
                    .collect();
                self.core.summoning.summon_choices = choices;
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            MonsterSetStep::Choice => {
                let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let pextra = *self
                    .core
                    .summoning
                    .summon_choices
                    .get(choice)
                    .expect("the selected option names the ordinary count or an extra effect");
                *extra = pextra;
                let mut releasable = 0xff_00ffu32;
                if let Some(pe) = pextra {
                    let (new_min, mut new_zone, rel) =
                        self.extra_summon_params(pe, target, 0x1f_001f);
                    releasable = rel;
                    if min_tribute < new_min {
                        *min_arg = new_min;
                    }
                    if let Some(pr) = *proc_effect {
                        let d = &self.effects[pr.0 as usize];
                        if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0
                        {
                            new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                        }
                    }
                    *zone_arg &= new_zone;
                }
                if proc_effect.is_some() {
                    return Flow::goto(MonsterSetStep::Confirm);
                }
                self.core.summoning.tributes.clear();
                let (mut min, mut max) = self.set_tribute_count(target);
                min = min.max(min_tribute);
                if !self.player_can_summon_card(0x0100_0000, player.id(), target, player.id(), true)
                {
                    max = 0;
                }
                if max == 0 {
                    self.return_cards = super::cards::ReturnCards::default();
                    return Flow::goto(MonsterSetStep::Confirm);
                }
                if self.select_tributes(
                    target,
                    player,
                    zone,
                    min,
                    max,
                    releasable,
                    c::POS_FACEDOWN_DEFENSE as u32,
                    max_allowed,
                ) {
                    return Flow::Next;
                }
                Flow::goto(MonsterSetStep::Confirm)
            }
            MonsterSetStep::Tributes => {
                self.optional_tributes_answer(target, player, zone, *max_allowed);
                Flow::Next
            }
            MonsterSetStep::Confirm => {
                if proc_effect.is_none() {
                    if self.return_cards.canceled {
                        return Flow::Done;
                    }
                    if !self.return_cards.list.is_empty() {
                        self.core.summoning.tributes = self.return_cards.list.clone();
                    }
                }
                for e in self.card_filter_effect(target, c::EFFECT_MSET_COST as u32, true) {
                    if self.effects[e.0 as usize].operation != 0 {
                        self.events
                            .sub_solving_event
                            .push(crate::chain::TEvent::default());
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: e,
                            player: player.id(),
                        });
                    }
                }
                if proc_effect.is_some() {
                    Flow::goto(MonsterSetStep::Procedure)
                } else {
                    Flow::Next
                }
            }
            MonsterSetStep::Release => {
                let tributes = std::mem::take(&mut self.core.summoning.tributes);
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_location = crate::field::HAND;
                    k.summon_pzone = false;
                    k.summon_type = 0x1000_0000; // SUMMON_TYPE_NORMAL
                }
                if !tributes.is_empty() {
                    for &t in &tributes {
                        self.cards[t.0 as usize].reason_card = Some(target);
                    }
                    self.card_set_material(target, tributes.clone());
                    self.release(
                        tributes,
                        None,
                        (c::REASON_SUMMON | c::REASON_MATERIAL) as u32,
                        Some(player),
                    );
                    self.cards[target.0 as usize].summon_type |= 0x0100_0000; // SUMMON_TYPE_ADVANCE
                    self.adjust_all();
                }
                self.cards[target.0 as usize].summon_player = Some(player);
                self.cards[target.0 as usize].reason_effect = None;
                self.cards[target.0 as usize].reason_player = player.id();
                Flow::goto(MonsterSetStep::Break)
            }
            MonsterSetStep::Procedure => {
                let pe = proc_effect.expect("step 6 runs for a procedure");
                self.set_returns_i32(1);
                if self.effects[pe.0 as usize].target != 0 {
                    self.core.proc_params =
                        self.summon_procedure_params(target, min_tribute, zone, *extra);
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteTarget {
                        effect: pe,
                        player: player.id(),
                    });
                }
                Flow::Next
            }
            MonsterSetStep::Run => {
                let pe = proc_effect.expect("step 7 runs for a procedure");
                if self.returns_i32() == 0 {
                    return Flow::Done;
                }
                let value = self.effect_get_value(pe, Some(target), &[]) as u32;
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_type = (value & 0x0fff_ffff) | 0x1000_0000;
                    k.summon_location = crate::field::HAND;
                    k.summon_pzone = false;
                    k.summon_player = Some(player);
                    k.reason_effect = Some(pe);
                    k.reason_player = player.id();
                }
                if self.effects[pe.0 as usize].operation != 0 {
                    self.core.proc_params =
                        self.summon_procedure_params(target, min_tribute, zone, *extra);
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: pe,
                        player: player.id(),
                    });
                }
                self.effect_dec_count(pe, player.id());
                Flow::Next
            }
            MonsterSetStep::Break => {
                self.break_effect(true);
                if ignore_count {
                    return Flow::Next;
                }
                match *extra {
                    None => self.core.summoning.summon_count[p] += 1,
                    Some(pextra) => {
                        self.core.summoning.extra_summon[p] = true;
                        if let Some(handler) = self.effects[pextra.0 as usize].handler {
                            let code = self.cards[handler.0 as usize].data.code;
                            emit!(self, |w| {
                                w.u8(c::MSG_HINT as u8)
                                    .u8(c::HINT_CARD as u8)
                                    .u8(0)
                                    .u64(u64::from(code));
                            });
                        }
                        if self.effects[pextra.0 as usize].operation != 0 {
                            self.core.proc_params = vec![super::ProcParam::Card(target)];
                            self.events
                                .sub_solving_event
                                .push(crate::chain::TEvent::default());
                            self.proc.emplace(Unit::ExecuteOperation {
                                effect: pextra,
                                player: player.id(),
                            });
                        }
                    }
                }
                Flow::Next
            }
            MonsterSetStep::Place => {
                let mut targetplayer = player;
                let mut positions = c::POS_FACEDOWN_DEFENSE as u32;
                if let Some(pe) = *proc_effect {
                    let d = &self.effects[pe.0 as usize];
                    if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                        positions = u32::from(d.s_range) & c::POS_FACEDOWN as u32;
                        if d.o_range != 0 {
                            targetplayer =
                                Player::from_id(1 - player.id()).expect("a player id is 0 or 1");
                        }
                    }
                }
                self.card_enable_field_effect(target, false);
                self.move_to_field_reason(
                    target,
                    player,
                    targetplayer,
                    MZONE,
                    positions,
                    zone,
                    crate::zones::LOCATION_REASON_SET,
                );
                Flow::Next
            }
            MonsterSetStep::Control => {
                if let Some(controller) = self.cards[target.0 as usize].controller {
                    self.set_control(target, controller.id(), 0, 0);
                }
                self.core.phase_action = true;
                self.core.counts.activity[p][super::ACT_NORMALSUMMON] += 1;
                self.check_card_counter(target, 2, p as u8);
                let card = &mut self.cards[target.0 as usize];
                card.status |= c::STATUS_SUMMON_TURN as u32;
                card.summon_player = Some(player);
                let card = &self.cards[target.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_SET as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                self.adjust_instant();
                self.raise_event(
                    Some(target),
                    c::EVENT_MSET as u32,
                    *proc_effect,
                    0,
                    player.id(),
                    player.id(),
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[p] |= timing::MSET;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
            MonsterSetStep::Finish => Flow::Next,
        }
    }

    /// Upstream: `field::process(Processors::FlipSummon&)`, effect-free.
    pub(super) fn flip_summon(
        &mut self,
        player: Player,
        target: CardId,
        state: FlipSummonStep,
    ) -> Flow {
        let p = usize::from(player.id());
        match state {
            FlipSummonStep::Check => {
                let card = &self.cards[target.0 as usize];
                if card.location != MZONE || card.position & c::POS_FACEDOWN as u32 == 0 {
                    return Flow::Done;
                }
                for e in self.card_filter_effect(target, c::EFFECT_FLIPSUMMON_COST as u32, false) {
                    if self.effects[e.0 as usize].operation != 0 {
                        self.events
                            .sub_solving_event
                            .push(crate::chain::TEvent::default());
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: e,
                            player: player.id(),
                        });
                    }
                }
                Flow::Next
            }
            FlipSummonStep::Count => {
                self.core.phase_action = true;
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.counts.activity[p][super::ACT_FLIPSUMMON] += 1;
                    self.check_card_counter(target, 4, p as u8);
                }
                let fieldid = self.field.next_field_id();
                let card = &mut self.cards[target.0 as usize];
                card.fieldid = fieldid;
                card.previous.position = card.position;
                card.position = c::POS_FACEUP_ATTACK as u32;
                card.summon_player = Some(player);
                let card = &self.cards[target.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_FLIPSUMMONING as u8).u32(card.data.code);
                    card.write_info_location_summon(w);
                    card.write_summoner(w);
                });
                if self
                    .card_is_affected_by_effect(target, c::EFFECT_CANNOT_DISABLE_FLIP_SUMMON as u32)
                    .is_some()
                {
                    return Flow::goto(FlipSummonStep::Resolve);
                }
                let card = &mut self.cards[target.0 as usize];
                card.status |= c::STATUS_SUMMONING as u32;
                card.status &= !(c::STATUS_SUMMON_DISABLED as u32);
                self.raise_event(
                    Some(target),
                    c::EVENT_FLIP_SUMMON as u32,
                    None,
                    0,
                    player.id(),
                    player.id(),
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
            FlipSummonStep::Negated => {
                // negated (`Duel.NegateSummon`)
                if self.cards[target.0 as usize].status & c::STATUS_SUMMONING as u32 != 0 {
                    return Flow::Next;
                }
                if u64::from(self.cards[target.0 as usize].location) == c::LOCATION_MZONE {
                    self.send_to_grave(
                        vec![target],
                        c::REASON_RULE as u32,
                        Some(player),
                        Some(player),
                    );
                }
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Done
            }
            FlipSummonStep::Resolve => {
                let card = &mut self.cards[target.0 as usize];
                card.status &= !(c::STATUS_SUMMONING as u32);
                self.card_enable_field_effect(target, true);
                self.cards[target.0 as usize].status |= c::STATUS_FLIP_SUMMON_TURN as u32;
                Flow::Next
            }
            FlipSummonStep::Counter => {
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.counts.activity[p][super::ACT_FLIPSUMMON] += 1;
                    self.check_card_counter(target, 4, p as u8);
                }
                emit!(self, |w| {
                    w.u8(c::MSG_FLIPSUMMONED as u8);
                });
                self.adjust_instant();
                for code in [
                    c::EVENT_FLIP,
                    c::EVENT_FLIP_SUMMON_SUCCESS,
                    c::EVENT_CHANGE_POS,
                ] {
                    self.raise_single_event(
                        target,
                        None,
                        code as u32,
                        None,
                        0,
                        player.id(),
                        player.id(),
                        0,
                    );
                }
                self.process_single_event();
                for code in [
                    c::EVENT_FLIP,
                    c::EVENT_FLIP_SUMMON_SUCCESS,
                    c::EVENT_CHANGE_POS,
                ] {
                    self.raise_event(
                        Some(target),
                        code as u32,
                        None,
                        0,
                        player.id(),
                        player.id(),
                        0,
                    );
                }
                self.process_instant_event();
                self.adjust_all();
                if self.core.chains.current_chain.is_empty() {
                    self.core.hint_timing[p] |= timing::FLIPSUMMON;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
            FlipSummonStep::Finish => Flow::Next,
        }
    }

    /// Upstream: `field::change_position(card*, reason_effect, reason_player, npos, flag, enable)`.
    pub(crate) fn change_position_one(
        &mut self,
        target: CardId,
        npos: u32,
        reason_player: u8,
        enable: bool,
    ) {
        self.change_position_effect(vec![(target, npos)], None, reason_player, enable);
    }

    /// The end of `field::change_position`: the targets with their `position_param`.
    pub(crate) fn change_position_effect(
        &mut self,
        targets: Vec<(CardId, u32)>,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        enable: bool,
    ) {
        self.proc.emplace(Unit::ChangePos {
            targets,
            reason_effect,
            reason_player,
            enable,
            oppo_selection: false,
        });
    }

    /// The positions `EFFECT_CANNOT_CHANGE_POS_E` keeps `reason_effect` from changing the card to. An effect with no value (or
    /// whose function returns 0) bars all of them; a value with no position bit, such as 0x100, bars none.
    fn positions_barred_to_effect(
        &mut self,
        card: CardId,
        reason_effect: Option<crate::ids::EffectId>,
    ) -> u32 {
        let mut barred = 0;
        for e in self.card_filter_effect(card, c::EFFECT_CANNOT_CHANGE_POS_E as u32, true) {
            let value =
                self.effect_get_value_args(e, &[crate::effects::CArg::Effect(reason_effect)]);
            // the test for 0 comes before the cut to a position
            barred |= match value {
                0 => (c::POS_FACEUP | c::POS_FACEDOWN) as u32,
                v => u32::from(v as u8),
            };
        }
        barred
    }

    /// Upstream: `field::process(Processors::ChangePos&)`.
    pub(super) fn change_pos(
        &mut self,
        targets: &mut Vec<(CardId, u32)>,
        reason_effect: Option<crate::ids::EffectId>,
        reason_player: u8,
        enable: bool,
        oppo_selection: &mut bool,
        state: ChangePosStep,
    ) -> Flow {
        match state {
            ChangePosStep::Filter => {
                let mut kept = Vec::with_capacity(targets.len());
                for &(id, param) in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    let t = u64::from(card.data.card_type);
                    let (npos, opos) = (param & 0xff, card.position);
                    let faceup_to_down =
                        opos & c::POS_FACEUP as u32 != 0 && npos & c::POS_FACEDOWN as u32 != 0;
                    let turn_set_ok = t & c::TYPE_TOKEN != 0
                        || (t & c::TYPE_LINK == 0 && opos & c::POS_FACEDOWN as u32 == 0);
                    let affected =
                        reason_effect.is_none() || self.card_is_affected_by(id, reason_effect);
                    let card = &self.cards[id.0 as usize];
                    if (card.location != MZONE && card.location != crate::field::SZONE)
                        || (t & c::TYPE_LINK != 0 && t & c::TYPE_MONSTER != 0)
                        || u64::from(card.status) & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP)
                            != 0
                        || !affected
                        || npos == opos
                        || (faceup_to_down && !turn_set_ok)
                    {
                        continue;
                    }
                    if reason_effect.is_some()
                        && npos & self.positions_barred_to_effect(id, reason_effect) != 0
                    {
                        continue;
                    }
                    kept.push((id, param));
                }
                *targets = kept;
                self.core.summoning.pos_to_grave.clear();
                Flow::Next
            }
            // 1-3: Trap Monsters turned face-down need Spell/Trap Zones: the player of the position change, then the other
            // player (`oppo_selection`), keep as many as there are free zones; the rest go to the Graveyard.
            ChangePosStep::Ask => {
                let playerid = if *oppo_selection {
                    1u8.wrapping_sub(reason_player)
                } else {
                    reason_player
                };
                let mut ssets = Vec::new();
                for &(id, param) in targets.iter() {
                    let (position, controller) = (
                        self.cards[id.0 as usize].position,
                        self.cards[id.0 as usize].controller.map(Player::id),
                    );
                    if position & c::POS_FACEUP as u32 != 0
                        && param & 0xff & c::POS_FACEDOWN as u32 != 0
                        && self.card_get_type(id) as u64 & c::TYPE_TRAPMONSTER != 0
                        && controller == Some(playerid)
                    {
                        ssets.push(id);
                    }
                }
                if ssets.is_empty() {
                    return Flow::goto(ChangePosStep::Repeat);
                }
                ssets.sort_unstable();
                self.return_cards = super::cards::ReturnCards::default();
                self.refresh_location_info_instant();
                let (fcount, _) = self.useable_count_other(
                    None,
                    playerid,
                    crate::field::SZONE,
                    playerid,
                    0,
                    0xff,
                );
                if fcount <= 0 {
                    for id in ssets {
                        if !self.core.summoning.pos_to_grave.contains(&id) {
                            self.core.summoning.pos_to_grave.push(id);
                        }
                        targets.retain(|t| t.0 != id);
                    }
                    Flow::goto(ChangePosStep::Repeat)
                } else if ssets.len() as i32 > fcount {
                    let ct = u8::try_from(ssets.len() as i32 - fcount).unwrap_or(u8::MAX);
                    self.core.selection.select_cards = ssets;
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(playerid)
                            .u64(502);
                    });
                    self.proc.emplace(Unit::SelectCard {
                        player: Player::from_id(playerid)
                            .expect("a Trap Monster's controller is 0 or 1"),
                        cancelable: false,
                        min: ct,
                        max: ct,
                    });
                    Flow::Next
                } else {
                    Flow::Next
                }
            }
            ChangePosStep::Collect => {
                for id in self.return_cards.list.clone() {
                    if !self.core.summoning.pos_to_grave.contains(&id) {
                        self.core.summoning.pos_to_grave.push(id);
                    }
                    targets.retain(|t| t.0 != id);
                }
                Flow::Next
            }
            ChangePosStep::Repeat => {
                if !*oppo_selection {
                    *oppo_selection = true;
                    return Flow::goto(ChangePosStep::Ask);
                }
                Flow::Next
            }
            ChangePosStep::Apply => {
                let mut cv: Vec<(CardId, u32)> = targets.clone();
                cv.sort_by(|a, b| self.card_operation_less(a.0, b.0));
                let (mut flips, mut changed, mut equipings, mut ssets) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for (id, param) in cv {
                    let (opos, mut npos, flag) = (
                        self.cards[id.0 as usize].position,
                        param & 0xff,
                        param >> 16,
                    );
                    if u64::from(self.cards[id.0 as usize].data.card_type) & c::TYPE_TOKEN != 0
                        && npos & c::POS_FACEDOWN as u32 != 0
                    {
                        npos = c::POS_FACEUP_DEFENSE as u32;
                    }
                    let flipped_up =
                        opos & c::POS_FACEDOWN as u32 != 0 && npos & c::POS_FACEUP as u32 != 0;
                    let fieldid_for_flip = if flipped_up {
                        self.field.next_field_id()
                    } else {
                        0
                    };
                    let defense_attack = self
                        .card_is_affected_by_effect(id, c::EFFECT_DEFENSE_ATTACK as u32)
                        .is_some();
                    let card = &mut self.cards[id.0 as usize];
                    card.previous.position = opos;
                    card.position = npos;
                    if npos & c::POS_DEFENSE as u32 != 0 && !defense_attack {
                        card.status |= c::STATUS_ATTACK_CANCELED as u32;
                    }
                    card.status |= c::STATUS_JUST_POS as u32;
                    if flipped_up {
                        card.fieldid = fieldid_for_flip;
                        self.mark_unique_violation(id);
                    }
                    let card = &self.cards[id.0 as usize];
                    let control = card.controller.expect("on the field");
                    emit!(self, |w| {
                        w.u8(c::MSG_POS_CHANGE as u8)
                            .u32(card.data.code)
                            .u8(control.id())
                            .u8(card.location)
                            .u8(card.sequence as u8);
                        w.u8(opos as u8).u8(npos as u8);
                    });
                    self.core.hint_timing[usize::from(control.id())] |= timing::POS_CHANGE;
                    let on_mzone = self.cards[id.0 as usize].location == MZONE;
                    if flipped_up {
                        if on_mzone {
                            self.raise_single_event(
                                id,
                                None,
                                c::EVENT_FLIP as u32,
                                reason_effect,
                                0,
                                reason_player,
                                0,
                                flag,
                            );
                            flips.push(id);
                        }
                        if enable {
                            let delayed = reason_effect
                                .is_some_and(|e| self.effects[e.0 as usize].kind & 0x7f0 != 0)
                                && on_mzone;
                            if delayed {
                                self.core.triggers.delayed_enable_set.push(id);
                            } else {
                                self.card_enable_field_effect(id, true);
                            }
                        } else {
                            self.card_refresh_disable_status(id);
                        }
                    }
                    if on_mzone {
                        self.raise_single_event(
                            id,
                            None,
                            c::EVENT_CHANGE_POS as u32,
                            reason_effect,
                            0,
                            reason_player,
                            0,
                            0,
                        );
                        changed.push(id);
                    }
                    let mut trapmonster = false;
                    if opos & c::POS_FACEUP as u32 != 0 && npos & c::POS_FACEDOWN as u32 != 0 {
                        trapmonster = self.card_get_type(id) as u64 & c::TYPE_TRAPMONSTER != 0;
                        self.card_reset(id, c::RESET_TURN_SET as u32, c::RESET_EVENT as u32);
                        self.card_clear_card_target(id);
                        self.cards[id.0 as usize].status |= c::STATUS_SET_TURN as u32;
                        self.card_enable_field_effect(id, false);
                        self.cards[id.0 as usize].previous.location = 0;
                        self.cards[id.0 as usize].spsummon_counter = [0; 2];
                        self.cards[id.0 as usize].spsummon_counter_rst = [0; 2];
                    }
                    if npos & c::POS_FACEDOWN as u32 != 0 {
                        for e in self.cards[id.0 as usize].equiping_cards.clone() {
                            equipings.push(e);
                            self.card_unequip(e);
                        }
                        if self.cards[id.0 as usize].equiping_target.is_some() {
                            self.card_unequip(id);
                        }
                    }
                    if trapmonster {
                        self.refresh_location_info_instant();
                        let controller =
                            self.cards[id.0 as usize].controller.expect("on the field");
                        self.move_trap_monster_back(id, controller, c::POS_FACEDOWN as u32);
                        self.raise_single_event(
                            id,
                            None,
                            c::EVENT_SSET as u32,
                            reason_effect,
                            0,
                            reason_player,
                            0,
                            0,
                        );
                        ssets.push(id);
                    }
                }
                self.adjust_instant();
                self.process_single_event();
                if !flips.is_empty() {
                    self.raise_event_cards(
                        Some(flips),
                        c::EVENT_FLIP as u32,
                        reason_effect,
                        0,
                        reason_player,
                        0,
                        0,
                    );
                }
                if !ssets.is_empty() {
                    self.raise_event_cards(
                        Some(ssets),
                        c::EVENT_SSET as u32,
                        reason_effect,
                        0,
                        reason_player,
                        0,
                        0,
                    );
                }
                if !changed.is_empty() {
                    self.raise_event_cards(
                        Some(changed),
                        c::EVENT_CHANGE_POS as u32,
                        reason_effect,
                        0,
                        reason_player,
                        0,
                        0,
                    );
                }
                self.process_instant_event();
                if !equipings.is_empty() {
                    equipings.sort_unstable();
                    equipings.dedup();
                    self.destroy_cards(
                        equipings,
                        None,
                        (c::REASON_LOST_TARGET | c::REASON_RULE) as u32,
                        crate::chain::PLAYER_NONE,
                        0,
                    );
                }
                let to_grave = std::mem::take(&mut self.core.summoning.pos_to_grave);
                if !to_grave.is_empty() {
                    self.send_to_grave(to_grave, c::REASON_RULE as u32, None, None);
                }
                Flow::Next
            }
            ChangePosStep::Finish => {
                self.core.selection.operated_set = targets.iter().map(|t| t.0).collect();
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
        }
    }
}

#[cfg(test)]
mod change_pos_tests {
    use crate::api::{CardData, Duel, DuelError, Host, NewCard, PlayerConfig};
    use crate::types::constants as c;
    use crate::types::{Location, Player, Position};
    use std::borrow::Cow;

    struct Monsters;
    impl Host for Monsters {
        fn card_data(&mut self, code: u32) -> Option<CardData> {
            Some(CardData {
                code,
                card_type: (c::TYPE_MONSTER | c::TYPE_NORMAL) as u32,
                ..CardData::default()
            })
        }
        fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
            None
        }
    }

    const ATTACK: u32 = c::POS_FACEUP_ATTACK as u32;
    const DEFENSE: u32 = c::POS_FACEUP_DEFENSE as u32;
    const SET: u32 = c::POS_FACEDOWN_DEFENSE as u32;

    /// Two face-up attack monsters of player 1, `c0` and `c1`. `setup` registers effects, then a global effect of player 1 runs
    /// `body` at the start of the duel. `guard(kind)` makes an `EFFECT_CANNOT_CHANGE_POS_E` effect of `c0`. Returns the duel at
    /// its first prompt.
    fn duel(setup: &str, body: &str) -> Duel {
        let place = |sequence| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::MZONE,
            sequence,
            position: Position::FACEUP_ATTACK,
        };
        let config = PlayerConfig {
            life_points: 8000,
            starting_draw: 0,
            draw_per_turn: 0,
        };
        let mut d = Duel::builder(Monsters)
            .seed([1, 2, 3, 4])
            .player(Player::One, config)
            .player(Player::Two, config)
            .card(place(0))
            .card(place(1))
            .build()
            .unwrap();
        for i in 0..2 {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object(&format!("c{i}"), &h);
        }
        let src = format!(
            "SINGLE, FIELD = {}, {}
             function guard(kind)
                 local e = Effect.CreateEffect(c0); e:SetType(kind); e:SetCode({})
                 return e
             end
             {setup}
             local e = Effect.GlobalEffect(); e:SetType({}); e:SetCode({})
             e:SetOperation(function(e) running = e; {body} end)
             Duel.RegisterEffect(e, 0)",
            c::EFFECT_TYPE_SINGLE,
            c::EFFECT_TYPE_FIELD,
            c::EFFECT_CANNOT_CHANGE_POS_E,
            c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
            c::EVENT_STARTUP,
        );
        assert!(d.load_script("=t", src.as_bytes()));
        d.start();
        run(&mut d);
        d
    }

    fn run(d: &mut Duel) {
        for _ in 0..100 {
            if d.process() != crate::Status::Continue {
                break;
            }
        }
        assert_eq!(d.error(), None::<&DuelError>);
    }

    fn positions(d: &Duel) -> [u32; 2] {
        [d.cards[0].position, d.cards[1].position]
    }

    /// Both monsters are to be changed to `to`, with `value` (Lua, or nothing) as the value of `c0`'s effect.
    fn change_both(value: &str, to: u32) -> [u32; 2] {
        let d = duel(
            &format!("local g = guard(SINGLE); {value} c0:RegisterEffect(g)"),
            &format!("Duel.ChangePosition(Group.FromCards(c0, c1), {to})"),
        );
        positions(&d)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn without_a_value_an_effect_cannot_change_the_position_at_all() {
        assert_eq!(change_both("", DEFENSE), [ATTACK, DEFENSE]);
        assert_eq!(change_both("", SET), [ATTACK, SET]);
        // Raging Cloudian (c23639291) gives the effect with a client hint and the standard resets
        let hint = "g:SetProperty(0x4000000); g:SetReset(0x1000 | 0x1fe0000);";
        assert_eq!(change_both(hint, DEFENSE), [ATTACK, DEFENSE]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_value_forbids_only_its_positions() {
        let no_set = format!("g:SetValue({});", c::POS_FACEDOWN);
        assert_eq!(change_both(&no_set, SET), [ATTACK, SET]);
        assert_eq!(change_both(&no_set, DEFENSE), [DEFENSE, DEFENSE]);
        // Dino Brain Immunity (c300308007) returns 0x100, no position, for an effect it does not stop
        let none = "g:SetValue(function() return 0x100 end);";
        assert_eq!(change_both(none, DEFENSE), [DEFENSE, DEFENSE]);
        assert_eq!(change_both(none, SET), [SET, SET]);
        // as upstream: `true` is 1, `POS_FACEUP_ATTACK`, and `false` is 0, every position
        let yes = "g:SetValue(function() return true end);";
        assert_eq!(change_both(yes, DEFENSE), [DEFENSE, DEFENSE]);
        let no = "g:SetValue(function() return false end);";
        assert_eq!(change_both(no, DEFENSE), [ATTACK, DEFENSE]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn several_values_add_up() {
        let two = format!(
            "local h = guard(SINGLE); h:SetValue({SET}); c0:RegisterEffect(h); g:SetValue({DEFENSE});"
        );
        assert_eq!(change_both(&two, SET), [ATTACK, SET]);
        assert_eq!(change_both(&two, DEFENSE), [ATTACK, DEFENSE]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn the_value_function_gets_the_effect_that_changes_the_position() {
        let mut d = duel(
            "local g = guard(SINGLE)
             g:SetValue(function(e, te) same = e == g and te == running and 1 or 0; return 0 end)
             c0:RegisterEffect(g)",
            &format!("changed = Duel.ChangePosition(c0, {DEFENSE})"),
        );
        assert_eq!(d.script_global_integer("same"), Some(1));
        assert_eq!(d.script_global_integer("changed"), Some(0));
        assert_eq!(positions(&d), [ATTACK, ATTACK]);
    }

    /// The effect may come from a field effect of a card or from `Duel.RegisterEffect`.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn field_and_global_effects_forbid_it_too() {
        let field = |register: &str| {
            format!(
                "local g = guard(FIELD); g:SetTargetRange(4, 4)
                 g:SetTarget(function(e, tc) return tc == c1 end); {register}"
            )
        };
        let both = format!("Duel.ChangePosition(Group.FromCards(c0, c1), {DEFENSE})");
        let on_card = field("g:SetRange(4); c0:RegisterEffect(g)");
        assert_eq!(positions(&duel(&on_card, &both)), [DEFENSE, ATTACK]);
        let global = field("Duel.RegisterEffect(g, 0)");
        assert_eq!(positions(&duel(&global, &both)), [DEFENSE, ATTACK]);
    }

    /// The turn player's own change of position is not one by an effect.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn the_player_can_still_change_the_position() {
        let mut d = duel("c0:RegisterEffect(guard(SINGLE))", "");
        let frames = d.take_messages();
        let last = crate::wire::frames(&frames).unwrap().last().unwrap()[0];
        assert_eq!(last, c::MSG_SELECT_IDLECMD as u8);
        d.respond(&2u32.to_le_bytes()); // the first monster that can change its position
        run(&mut d);
        assert_eq!(positions(&d), [DEFENSE, ATTACK]);
    }
}
