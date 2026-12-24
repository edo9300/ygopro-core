//! The Destroy unit with its indestructibility, substitute and replacement effects.
//!
//! Upstream: `Processors::Destroy` (steps 0 to 5), `DestroyReplace` and `OperationReplace`
//! (the group form, steps 5 to 8, and the per-card form, steps 0 to 3), `card::is_destructable_by_effect`,
//! `card::check_indestructable_by_effect`, `field::operation_replace`. The battle variant (`Destroy` step 10,
//! `OperationReplace` steps 10 and up) is not ported: the battle code asserts that no such effect exists.

use super::{timing, DestroyReplaceStep, DestroyStep, Flow, Step, Unit};
use crate::api::Duel;
use crate::card::CardId;
use crate::chain::PLAYER_NONE;
use crate::effects::CArg;
use crate::ids::{EffectId, GroupId};
use crate::types::constants as c;
use crate::types::Player;

const COUNT_LIMIT: u32 = 0x0004;

impl Duel {
    /// Upstream: `effect::is_self_destroy_related`.
    fn effect_is_self_destroy_related(&self, e: EffectId) -> bool {
        [
            c::EFFECT_UNIQUE_CHECK,
            c::EFFECT_SELF_DESTROY,
            c::EFFECT_SELF_TOGRAVE,
        ]
        .contains(&u64::from(self.effects[e.0 as usize].code))
    }

    /// The Lua view of a card's `current.reason*`: `(reason_effect, reason, reason_player)`.
    fn card_reason_triple(&self, card: CardId) -> (Option<EffectId>, u32, u8) {
        let k = &self.cards[card.0 as usize];
        (k.reason_effect, k.reason, k.reason_player)
    }

    fn restore_temp_reason(&mut self, card: CardId) {
        let k = &mut self.cards[card.0 as usize];
        (k.reason, k.reason_effect, k.reason_player) = k.temp_reason;
        k.replace_destroy_fieldid = None;
    }

    pub(super) fn hint_card_of_effect(&mut self, e: EffectId) {
        let owner = self.effects[e.0 as usize]
            .owner
            .expect("an effect has an owner");
        let code = u64::from(self.cards[owner.0 as usize].data.code);
        emit!(self, |w| {
            w.u8(c::MSG_HINT as u8)
                .u8(c::HINT_CARD as u8)
                .u8(0)
                .u64(code);
        });
    }

    /// Upstream: `card::check_indestructable_by_effect`.
    pub(crate) fn card_check_indestructable_by_effect(
        &mut self,
        card: CardId,
        effect: Option<EffectId>,
        player: u8,
    ) -> Option<EffectId> {
        effect?;
        for peff in self.card_filter_effect(card, c::EFFECT_INDESTRUCTABLE_EFFECT as u32, true) {
            if self.effect_check_value_condition(
                peff,
                &[
                    CArg::Effect(effect),
                    CArg::Int(i64::from(player)),
                    CArg::Card(card),
                ],
            ) {
                return Some(peff);
            }
        }
        None
    }

    /// Upstream: `card::is_destructable_by_effect`.
    pub(crate) fn card_is_destructable_by_effect(
        &mut self,
        card: CardId,
        effect: EffectId,
        player: u8,
    ) -> bool {
        if !self.card_is_affected_by(card, Some(effect)) {
            return false;
        }
        if self
            .card_check_indestructable_by_effect(card, Some(effect), player)
            .is_some()
        {
            return false;
        }
        let args = [
            CArg::Effect(Some(effect)),
            CArg::Int(c::REASON_EFFECT as i64),
            CArg::Int(i64::from(player)),
        ];
        for peff in self.card_filter_effect(card, c::EFFECT_INDESTRUCTABLE as u32, true) {
            if self.effect_check_value_condition(peff, &args) {
                return false;
            }
        }
        for peff in self.card_filter_effect(card, c::EFFECT_INDESTRUCTABLE_COUNT as u32, true) {
            let d = &self.effects[peff.0 as usize];
            if d.flag[0] & COUNT_LIMIT != 0 {
                if d.count_limit == 0 {
                    continue;
                }
                if self.effect_check_value_condition(peff, &args) {
                    return false;
                }
            } else {
                let ct = self.effect_get_value_args(peff, &args);
                if ct != 0 {
                    let id = self.effects[peff.0 as usize].id;
                    let used = self.cards[card.0 as usize]
                        .indestructable_effects
                        .get(&id)
                        .copied()
                        .unwrap_or(0);
                    if i64::from(used) < ct {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Upstream: `field::operation_replace(type, step, targets)`.
    pub(crate) fn operation_replace(
        &mut self,
        code: u64,
        start: DestroyReplaceStep,
        group: GroupId,
    ) {
        let is_destroy = code == c::EFFECT_DESTROY_REPLACE;
        let tp = self.infos.turn_player.id();
        let mut opponents = Vec::new();
        for e in self
            .field
            .effects
            .continuous
            .range(u32::try_from(code).unwrap_or(0))
        {
            if self.effect_handler_player(e) == tp {
                self.proc.emplace_at(
                    Unit::OperationReplace {
                        effect: Some(e),
                        group: Some(group),
                        target: None,
                        is_destroy,
                    },
                    start.index(),
                );
            } else {
                opponents.push(e);
            }
        }
        for e in opponents {
            self.proc.emplace_at(
                Unit::OperationReplace {
                    effect: Some(e),
                    group: Some(group),
                    target: None,
                    is_destroy,
                },
                start.index(),
            );
        }
    }

    fn group_cards_of(&self, group: GroupId) -> Vec<CardId> {
        self.groups[group.0 as usize].container.clone()
    }

    fn group_remove(&mut self, group: GroupId, card: CardId) {
        let g = &mut self.groups[group.0 as usize];
        g.container.retain(|&k| k != card);
        g.iterator_dirty = true;
    }

    /// The continuous chain link an `OperationReplace` pushes, and the event it solves.
    fn push_replace_chain(&mut self, e: EffectId, evt: crate::chain::TEvent) {
        let mut chain = crate::chain::Chain::new(e);
        chain.triggering_player = evt.event_player;
        chain.evt = evt.clone();
        self.core.chains.continuous_chain.push(chain);
        self.events.solving_event.insert(0, evt.clone());
        self.events.sub_solving_event.push(evt);
        let player = self.effect_handler_player(e);
        self.proc.emplace(Unit::ExecuteTarget { effect: e, player });
    }

    /// Upstream: `field::process(Processors::OperationReplace&)`, steps 0 to 3 (one card) and 5 to 8 (the group).
    pub(super) fn operation_replace_unit(
        &mut self,
        replace_effect: Option<EffectId>,
        group: Option<GroupId>,
        target: Option<CardId>,
        is_destroy: bool,
        state: DestroyReplaceStep,
    ) -> Flow {
        // step 15 and 16 (`replace_effect` is null) run the operations the battle variant deferred
        if state == DestroyReplaceStep::Deferred || state == DestroyReplaceStep::DeferredPop {
            if state == DestroyReplaceStep::DeferredPop {
                self.core.chains.continuous_chain.pop();
                return Flow::goto(DestroyReplaceStep::Deferred);
            }
            if self.core.chains.desrep_chain.is_empty() {
                return Flow::Done;
            }
            let chain = self.core.chains.desrep_chain.remove(0);
            let (reffect, evt) = (chain.triggering_effect, chain.evt.clone());
            self.core.chains.continuous_chain.push(chain);
            if self.effects[reffect.0 as usize].operation == 0 {
                return Flow::Next;
            }
            self.events.sub_solving_event.push(evt);
            let player = self.effect_handler_player(reffect);
            self.proc.emplace(Unit::ExecuteOperation {
                effect: reffect,
                player,
            });
            return Flow::Next;
        }
        let replace_effect = replace_effect.expect("steps below 15 have an effect");
        let group = group.expect("steps below 15 have a group");
        let hp = self.effect_handler_player(replace_effect);
        match state {
            DestroyReplaceStep::BattleCheck | DestroyReplaceStep::BattleCheckB => {
                let evt = if state == DestroyReplaceStep::BattleCheck {
                    let target = target.expect("the per-card form has a target");
                    if self.returns_i32() != 0
                        || self.effects[replace_effect.0 as usize].target == 0
                    {
                        return Flow::Done;
                    }
                    let (reason_effect, reason, reason_player) = self.card_reason_triple(target);
                    crate::chain::TEvent {
                        event_cards: Some(group),
                        event_player: hp,
                        event_value: 0,
                        reason,
                        reason_effect,
                        reason_player,
                        ..Default::default()
                    }
                } else {
                    let cards = self.group_cards_of(group);
                    let Some(&pc) = cards.first() else {
                        return Flow::Done;
                    };
                    let (reason_effect, reason, reason_player) = self.card_reason_triple(pc);
                    crate::chain::TEvent {
                        event_cards: Some(group),
                        event_player: hp,
                        event_value: 0,
                        reason,
                        reason_effect,
                        reason_player,
                        ..Default::default()
                    }
                };
                if !self.effect_is_activateable(replace_effect, hp, &evt, [false; 5])
                    || (state == DestroyReplaceStep::BattleCheckB
                        && self.effects[replace_effect.0 as usize].value == 0)
                {
                    return Flow::Done;
                }
                let mut chain = crate::chain::Chain::new(replace_effect);
                chain.triggering_player = evt.event_player;
                chain.evt = evt.clone();
                self.core.chains.continuous_chain.push(chain);
                self.events.sub_solving_event.push(evt);
                self.proc.emplace(Unit::ExecuteTarget {
                    effect: replace_effect,
                    player: hp,
                });
                Flow::Next
            }
            DestroyReplaceStep::BattleApply | DestroyReplaceStep::BattleApplyB => {
                if self.returns_i32() != 0 {
                    if state == DestroyReplaceStep::BattleApply {
                        let target = target.expect("the per-card form has a target");
                        self.group_remove(group, target);
                        self.restore_temp_reason(target);
                        if is_destroy {
                            self.core.chains.destroy_canceled.push(target);
                        }
                    } else {
                        for card in self.group_cards_of(group) {
                            if self.effect_get_value(replace_effect, Some(card), &[]) != 0 {
                                self.restore_temp_reason(card);
                                if is_destroy {
                                    self.core.chains.destroy_canceled.push(card);
                                }
                                self.group_remove(group, card);
                            }
                        }
                    }
                    self.effect_dec_count(replace_effect, hp);
                    if let Some(front) = self.core.chains.continuous_chain.first().cloned() {
                        self.core.chains.desrep_chain.push(front);
                    }
                }
                if !self.core.chains.continuous_chain.is_empty() {
                    self.core.chains.continuous_chain.remove(0);
                }
                Flow::Done
            }
            DestroyReplaceStep::Check => {
                let target = target.expect("the per-card form has a target");
                if self.returns_i32() != 0 || self.effects[replace_effect.0 as usize].target == 0 {
                    return Flow::Done;
                }
                let (reason_effect, reason, reason_player) = self.card_reason_triple(target);
                let evt = crate::chain::TEvent {
                    event_cards: Some(group),
                    event_player: hp,
                    event_value: 0,
                    reason,
                    reason_effect,
                    reason_player,
                    ..Default::default()
                };
                if !self.effect_is_activateable(replace_effect, hp, &evt, [false; 5]) {
                    return Flow::Done;
                }
                self.push_replace_chain(replace_effect, evt);
                Flow::Next
            }
            DestroyReplaceStep::Confirm => {
                let target = target.expect("the per-card form has a target");
                if self.returns_i32() != 0 {
                    let self_destroy = self.cards[target.0 as usize]
                        .reason_effect
                        .is_some_and(|re| self.effect_is_self_destroy_related(re));
                    if !self_destroy {
                        self.group_remove(group, target);
                        self.restore_temp_reason(target);
                        if is_destroy {
                            self.core.chains.destroy_canceled.push(target);
                        }
                    }
                    self.effect_dec_count(replace_effect, hp);
                    Flow::Next
                } else {
                    Flow::goto(DestroyReplaceStep::Pop)
                }
            }
            DestroyReplaceStep::Operate | DestroyReplaceStep::GroupOperate => {
                if self.effects[replace_effect.0 as usize].operation == 0 {
                    return Flow::Next;
                }
                let first = self
                    .events
                    .solving_event
                    .first()
                    .cloned()
                    .unwrap_or_default();
                self.events.sub_solving_event.push(first);
                self.proc.emplace(Unit::ExecuteOperation {
                    effect: replace_effect,
                    player: hp,
                });
                Flow::Next
            }
            DestroyReplaceStep::Pop | DestroyReplaceStep::GroupPop => {
                self.core.chains.continuous_chain.pop();
                if !self.events.solving_event.is_empty() {
                    self.events.solving_event.remove(0);
                }
                Flow::Done
            }
            DestroyReplaceStep::Group => {
                let cards = self.group_cards_of(group);
                let Some(&pc) = cards.first() else {
                    return Flow::Done;
                };
                let (reason_effect, reason, reason_player) = self.card_reason_triple(pc);
                let evt = crate::chain::TEvent {
                    event_cards: Some(group),
                    event_player: hp,
                    event_value: 0,
                    reason,
                    reason_effect,
                    reason_player,
                    ..Default::default()
                };
                if !self.effect_is_activateable(replace_effect, hp, &evt, [false; 5])
                    || self.effects[replace_effect.0 as usize].value == 0
                {
                    return Flow::Done;
                }
                self.push_replace_chain(replace_effect, evt);
                Flow::Next
            }
            DestroyReplaceStep::GroupCheck => {
                if self.returns_i32() != 0 {
                    for card in self.group_cards_of(group) {
                        let self_destroy = self.cards[card.0 as usize]
                            .reason_effect
                            .is_some_and(|re| self.effect_is_self_destroy_related(re));
                        if self.effect_get_value(replace_effect, Some(card), &[]) != 0
                            && !self_destroy
                        {
                            self.restore_temp_reason(card);
                            if is_destroy {
                                self.core.chains.destroy_canceled.push(card);
                            }
                            self.group_remove(group, card);
                        }
                    }
                    self.effect_dec_count(replace_effect, hp);
                    Flow::Next
                } else {
                    Flow::goto(DestroyReplaceStep::GroupPop)
                }
            }
            DestroyReplaceStep::Finish
            | DestroyReplaceStep::Deferred
            | DestroyReplaceStep::DeferredPop => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::ReleaseReplace&)`.
    pub(super) fn release_replace_unit(&mut self, group: GroupId, target: CardId) -> Flow {
        let location = u64::from(self.cards[target.0 as usize].location);
        if location & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
            self.restore_temp_reason(target);
            self.group_remove(group, target);
            return Flow::Done;
        }
        if !self.groups[group.0 as usize].container.contains(&target) {
            return Flow::Done;
        }
        if self.cards[target.0 as usize].reason & c::REASON_RULE as u32 == 0 {
            self.set_returns_i32(0);
            let effects: Vec<EffectId> = self.cards[target.0 as usize]
                .effects
                .single
                .range(c::EFFECT_RELEASE_REPLACE as u32);
            for peff in effects {
                self.proc.emplace(Unit::OperationReplace {
                    effect: Some(peff),
                    group: Some(group),
                    target: Some(target),
                    is_destroy: false,
                });
            }
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::SendToReplace&)`.
    pub(super) fn send_to_replace_unit(&mut self, group: GroupId, target: CardId) -> Flow {
        if !self.groups[group.0 as usize].container.contains(&target) {
            return Flow::Done;
        }
        let k = &self.cards[target.0 as usize];
        if k.location == k.sendto.location && k.controller == k.sendto.player {
            self.restore_temp_reason(target);
            self.group_remove(group, target);
            return Flow::Done;
        }
        if self.cards[target.0 as usize].reason & c::REASON_RULE as u32 == 0 {
            self.set_returns_i32(0);
            let effects: Vec<EffectId> = self.cards[target.0 as usize]
                .effects
                .single
                .range(c::EFFECT_SEND_REPLACE as u32);
            for peff in effects {
                self.proc.emplace(Unit::OperationReplace {
                    effect: Some(peff),
                    group: Some(group),
                    target: Some(target),
                    is_destroy: false,
                });
            }
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::DestroyReplace&)` with `battle == false`.
    pub(super) fn destroy_replace_unit(
        &mut self,
        group: GroupId,
        target: CardId,
        battle: bool,
    ) -> Flow {
        let location = u64::from(self.cards[target.0 as usize].location);
        if location & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
            self.restore_temp_reason(target);
            self.cards[target.0 as usize].status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
            self.group_remove(group, target);
            return Flow::Done;
        }
        if !self.groups[group.0 as usize].container.contains(&target) {
            return Flow::Done;
        }
        self.set_returns_i32(0);
        let effects: Vec<EffectId> =
            self.card_filter_single_continuous_effect(target, c::EFFECT_DESTROY_REPLACE as u32);
        for peff in effects {
            let unit = Unit::OperationReplace {
                effect: Some(peff),
                group: Some(group),
                target: Some(target),
                is_destroy: true,
            };
            if battle {
                self.proc.emplace_at(
                    unit,
                    super::Step::index(super::DestroyReplaceStep::BattleCheck),
                );
            } else {
                self.proc.emplace(unit);
            }
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::Destroy&)`, steps 0 to 5 (the battle variant enters at step 3).
    pub(super) fn destroy_unit(
        &mut self,
        targets: &mut Vec<CardId>,
        group: &mut Option<GroupId>,
        reason_effect: Option<EffectId>,
        reason: u32,
        reason_player: u8,
        state: DestroyStep,
    ) -> Flow {
        let rp = reason_player;
        // the sub-units edit the shared group; this unit's list follows it
        if state != DestroyStep::Begin {
            if let Some(g) = *group {
                *targets = self.group_cards_of(g);
            }
        }
        match state {
            DestroyStep::Begin => {
                let mut extra: Vec<CardId> = Vec::new();
                let mut indestructable_set: Vec<CardId> = Vec::new();
                let mut indestructable_effects: Vec<EffectId> = Vec::new();
                let mut substituted: Vec<CardId> = Vec::new();
                let note = |set: &mut Vec<EffectId>, e: EffectId| {
                    if !set.contains(&e) {
                        set.push(e);
                    }
                };
                for pcard in targets.clone() {
                    let (card_location, overlay) = {
                        let k = &self.cards[pcard.0 as usize];
                        (u64::from(k.location), k.overlay_target.is_some())
                    };
                    if overlay || card_location & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
                        indestructable_set.push(pcard);
                        continue;
                    }
                    let (c_re, c_reason, c_rp) = self.card_reason_triple(pcard);
                    if c_reason & (c::REASON_RULE | c::REASON_COST) as u32 == 0 {
                        let mut is_destructable = true;
                        if c_re.is_none() || self.card_is_affected_by(pcard, c_re) {
                            if let Some(ie) =
                                self.card_check_indestructable_by_effect(pcard, c_re, c_rp)
                            {
                                if u64::from(rp) != c::PLAYER_SELFDES {
                                    note(&mut indestructable_effects, ie);
                                }
                                is_destructable = false;
                            }
                        } else {
                            is_destructable = false;
                        }
                        if !is_destructable {
                            indestructable_set.push(pcard);
                            continue;
                        }
                    }
                    let args = [
                        CArg::Effect(c_re),
                        CArg::Int(i64::from(c_reason)),
                        CArg::Int(i64::from(c_rp)),
                    ];
                    let eset =
                        self.card_filter_effect(pcard, c::EFFECT_INDESTRUCTABLE as u32, true);
                    if !eset.is_empty() {
                        let mut is_destructable = true;
                        for peff in eset {
                            if self.effect_check_value_condition(peff, &args) {
                                if u64::from(rp) != c::PLAYER_SELFDES {
                                    note(&mut indestructable_effects, peff);
                                }
                                is_destructable = false;
                                break;
                            }
                        }
                        if !is_destructable {
                            indestructable_set.push(pcard);
                            continue;
                        }
                    }
                    let eset =
                        self.card_filter_effect(pcard, c::EFFECT_INDESTRUCTABLE_COUNT as u32, true);
                    if !eset.is_empty() {
                        let mut is_destructable = true;
                        for peff in eset {
                            let d = &self.effects[peff.0 as usize];
                            if d.flag[0] & COUNT_LIMIT != 0 {
                                if d.count_limit == 0 {
                                    continue;
                                }
                                if self.effect_check_value_condition(peff, &args) {
                                    note(&mut indestructable_effects, peff);
                                    is_destructable = false;
                                }
                            } else {
                                let ct = self.effect_get_value_args(peff, &args);
                                if ct != 0 {
                                    let id = self.effects[peff.0 as usize].id;
                                    let used = self.cards[pcard.0 as usize]
                                        .indestructable_effects
                                        .entry(id)
                                        .or_insert(0);
                                    *used += 1;
                                    if i64::from(*used) <= ct {
                                        note(&mut indestructable_effects, peff);
                                        is_destructable = false;
                                    }
                                }
                            }
                        }
                        if !is_destructable {
                            indestructable_set.push(pcard);
                            continue;
                        }
                    }
                    let eset =
                        self.card_filter_effect(pcard, c::EFFECT_DESTROY_SUBSTITUTE as u32, true);
                    if !eset.is_empty() {
                        let mut sub = false;
                        for peff in eset {
                            if self.effect_check_value_condition(peff, &args) {
                                let handler = self
                                    .effect_get_handler(peff)
                                    .expect("a substitute effect has a handler");
                                if !extra.contains(&handler) {
                                    extra.push(handler);
                                }
                                sub = true;
                            }
                        }
                        if sub {
                            self.restore_temp_reason(pcard);
                            self.core.chains.destroy_canceled.push(pcard);
                            substituted.push(pcard);
                        }
                    }
                }
                targets.retain(|k| !substituted.contains(k));
                for &pcard in &indestructable_set {
                    self.restore_temp_reason(pcard);
                    self.cards[pcard.0 as usize].status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                }
                targets.retain(|k| !indestructable_set.contains(k));
                extra.sort_unstable();
                for rep in extra {
                    if targets.contains(&rep) {
                        continue;
                    }
                    let k = &mut self.cards[rep.0 as usize];
                    k.temp_reason = (k.reason, k.reason_effect, k.reason_player);
                    k.reason = (c::REASON_EFFECT | c::REASON_DESTROY | c::REASON_REPLACE) as u32;
                    k.replace_destroy_fieldid = Some(k.fieldid);
                    k.reason_effect = None;
                    k.reason_player = k.controller.map_or(PLAYER_NONE, Player::id);
                    k.sendto = super::cards::SendToParam {
                        player: Some(k.owner),
                        position: c::POS_FACEUP as u32,
                        location: crate::field::GRAVE,
                        sequence: 0,
                        check_cb: false,
                    };
                    targets.push(rep);
                }
                targets.sort_unstable();
                indestructable_effects.sort_by_key(|e| self.effects[e.0 as usize].id);
                for peff in indestructable_effects {
                    self.effect_dec_count(peff, PLAYER_NONE);
                    self.hint_card_of_effect(peff);
                }
                let g = self.new_event_group(targets.clone());
                *group = Some(g);
                self.operation_replace(c::EFFECT_DESTROY_REPLACE, DestroyReplaceStep::Group, g);
                Flow::Next
            }
            DestroyStep::Replace => {
                let g = group.expect("step 0 made the group");
                for pcard in targets.clone() {
                    self.proc.emplace(Unit::DestroyReplace {
                        group: g,
                        target: pcard,
                        battle: false,
                    });
                }
                Flow::Next
            }
            DestroyStep::Cancel => {
                for pcard in std::mem::take(&mut self.core.chains.destroy_canceled) {
                    self.cards[pcard.0 as usize].status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                }
                Flow::Next
            }
            DestroyStep::Check => {
                if targets.is_empty() {
                    self.set_returns_i32(0);
                    self.core.selection.operated_set.clear();
                    return Flow::Done;
                }
                let mut cv = targets.clone();
                if cv.len() > 1 {
                    cv.sort_by(|&a, &b| self.card_operation_less(a, b));
                }
                let mut kept = Vec::with_capacity(targets.len());
                for id in cv {
                    let card = &mut self.cards[id.0 as usize];
                    if u64::from(card.location) & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                        continue;
                    }
                    card.reason |= c::REASON_DESTROY as u32;
                    if card.reason & c::REASON_REPLACE as u32 != 0 {
                        // also the substitutes of a battle destruction, which come here with their reason set
                        card.replace_destroy_fieldid = Some(card.fieldid);
                    }
                    let control = card.controller.expect("on the field or in hand");
                    let (e, r, p) = (card.reason_effect, card.reason, card.reason_player);
                    self.core.hint_timing[usize::from(control.id())] |= timing::DESTROY;
                    self.raise_single_event(id, None, c::EVENT_DESTROY as u32, e, r, p, 0, 0);
                    kept.push(id);
                }
                kept.sort_unstable();
                *targets = kept;
                if let Some(g) = *group {
                    self.groups[g.0 as usize].container = targets.clone();
                }
                self.adjust_instant();
                self.process_single_event();
                self.raise_event_cards(
                    Some(targets.clone()),
                    c::EVENT_DESTROY as u32,
                    reason_effect,
                    reason,
                    rp,
                    0,
                    0,
                );
                self.process_instant_event();
                Flow::Next
            }
            DestroyStep::Send => {
                for &id in targets.iter() {
                    let card = &mut self.cards[id.0 as usize];
                    card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                    if card.sendto.location == 0 {
                        card.sendto.location = crate::field::GRAVE;
                    }
                }
                // a redirected destination the card cannot go to falls back to the Graveyard
                for id in targets.clone() {
                    let (dest, pos) = (
                        u64::from(self.cards[id.0 as usize].sendto.location),
                        self.cards[id.0 as usize].sendto.position,
                    );
                    let _ = pos;
                    let card_re = self.cards[id.0 as usize].reason_effect;
                    let ok = if dest == c::LOCATION_HAND
                        || dest == c::LOCATION_DECK
                        || dest == c::LOCATION_REMOVED
                    {
                        self.card_can_go_to(dest, id, rp, reason, card_re)
                    } else {
                        true
                    };
                    if !ok {
                        self.cards[id.0 as usize].sendto.location = crate::field::GRAVE;
                    }
                }
                let sendtargets = self.new_event_group(targets.clone());
                self.operation_replace(
                    c::EFFECT_SEND_REPLACE,
                    DestroyReplaceStep::Group,
                    sendtargets,
                );
                let mut unit = Unit::send_to(
                    targets.clone(),
                    reason_effect,
                    reason | c::REASON_DESTROY as u32,
                    Player::from_id(rp),
                );
                if let Unit::SendTo { selfdes, group, .. } = &mut unit {
                    *selfdes = u64::from(rp) == c::PLAYER_SELFDES;
                    *group = Some(sendtargets);
                }
                self.proc
                    .emplace_at(unit, super::Step::index(super::SendToStep::Replace));
                Flow::Next
            }
            DestroyStep::BattleBegin => {
                let g = group.expect("the battle code made the group");
                let mut substituted: Vec<CardId> = Vec::new();
                let mut gone: Vec<CardId> = Vec::new();
                for pcard in targets.clone() {
                    let (card_location, overlay) = {
                        let k = &self.cards[pcard.0 as usize];
                        (u64::from(k.location), k.overlay_target.is_some())
                    };
                    if overlay || card_location & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
                        self.restore_temp_reason(pcard);
                        self.cards[pcard.0 as usize].status &=
                            !(c::STATUS_DESTROY_CONFIRMED as u32);
                        gone.push(pcard);
                        continue;
                    }
                    let (c_re, c_reason, c_rp) = self.card_reason_triple(pcard);
                    let args = [
                        CArg::Effect(c_re),
                        CArg::Int(i64::from(c_reason)),
                        CArg::Int(i64::from(c_rp)),
                    ];
                    let mut indes = false;
                    for peff in
                        self.card_filter_effect(pcard, c::EFFECT_INDESTRUCTABLE as u32, true)
                    {
                        if self.effect_check_value_condition(peff, &args) {
                            self.hint_card_of_effect(peff);
                            indes = true;
                            break;
                        }
                    }
                    if !indes {
                        for peff in self.card_filter_effect(
                            pcard,
                            c::EFFECT_INDESTRUCTABLE_COUNT as u32,
                            true,
                        ) {
                            let d = &self.effects[peff.0 as usize];
                            if d.flag[0] & COUNT_LIMIT != 0 {
                                if d.count_limit == 0 {
                                    continue;
                                }
                                if self.effect_check_value_condition(peff, &args) {
                                    self.effect_dec_count(peff, PLAYER_NONE);
                                    self.hint_card_of_effect(peff);
                                    indes = true;
                                }
                            } else {
                                let ct = self.effect_get_value_args(peff, &args);
                                if ct != 0 {
                                    let id = self.effects[peff.0 as usize].id;
                                    let used = self.cards[pcard.0 as usize]
                                        .indestructable_effects
                                        .entry(id)
                                        .or_insert(0);
                                    *used += 1;
                                    if i64::from(*used) <= ct {
                                        self.hint_card_of_effect(peff);
                                        indes = true;
                                    }
                                }
                            }
                        }
                    }
                    if indes {
                        self.restore_temp_reason(pcard);
                        self.cards[pcard.0 as usize].status &=
                            !(c::STATUS_DESTROY_CONFIRMED as u32);
                        gone.push(pcard);
                        continue;
                    }
                    let mut sub = false;
                    for peff in
                        self.card_filter_effect(pcard, c::EFFECT_DESTROY_SUBSTITUTE as u32, true)
                    {
                        if self.effect_check_value_condition(peff, &args) {
                            let handler = self
                                .effect_get_handler(peff)
                                .expect("a substitute effect has a handler");
                            if !self.core.battle.battle_destroy_rep.contains(&handler) {
                                self.core.battle.battle_destroy_rep.push(handler);
                            }
                            sub = true;
                        }
                    }
                    if sub {
                        self.restore_temp_reason(pcard);
                        self.core.chains.destroy_canceled.push(pcard);
                        substituted.push(pcard);
                    }
                }
                targets.retain(|k| !gone.contains(k) && !substituted.contains(k));
                self.groups[g.0 as usize].container = targets.clone();
                if !targets.is_empty() {
                    self.operation_replace(
                        c::EFFECT_DESTROY_REPLACE,
                        DestroyReplaceStep::BattleCheckB,
                        g,
                    );
                }
                Flow::Next
            }
            DestroyStep::BattleReplace => {
                let g = group.expect("the battle code made the group");
                for pcard in targets.clone() {
                    self.proc.emplace(Unit::DestroyReplace {
                        group: g,
                        target: pcard,
                        battle: true,
                    });
                }
                Flow::Next
            }
            DestroyStep::BattleCancel => {
                for pcard in std::mem::take(&mut self.core.chains.destroy_canceled) {
                    self.cards[pcard.0 as usize].status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                }
                Flow::Done
            }
            DestroyStep::Finish => {
                self.core.selection.operated_set = targets
                    .iter()
                    .copied()
                    .filter(|&id| self.cards[id.0 as usize].reason & c::REASON_REPLACE as u32 == 0)
                    .collect();
                self.set_returns_i32(
                    i32::try_from(self.core.selection.operated_set.len()).unwrap_or(i32::MAX),
                );
                Flow::Done
            }
        }
    }
}
