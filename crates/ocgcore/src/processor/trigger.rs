//! Trigger and quick-effect windows: `PointEvent`, `QuickEffect` and `SelectChain`.
//!
//! Upstream: `field::process(Processors::PointEvent&)`, `QuickEffect`, `SelectChain`, and
//! `field::check_trigger_effect`, `check_nonpublic_trigger`, `check_spself_from_hand_trigger`,
//! `effect::is_chainable`, `effect::is_condition_check`.
//!
//! Registries this slice does not model (quick, activate and continuous effects, delayed quick
//! effects, optional triggers that need `SelectEffectYesNo`) fail loudly where upstream would
//! look at them, instead of silently skipping them.

use super::{timing, Flow, Frame, PointStep, PromptState, QuickStep, Unit};
use crate::api::Duel;
use crate::chain::{eflag, Chain, TEvent, CHAIN_HAND_TRIGGER, PLAYER_NONE};
use crate::ids::{CardId, EffectId};
use crate::types::constants as c;
use crate::types::Player;

impl Duel {
    fn controller_id(&self, card: CardId) -> u8 {
        self.cards[card.0 as usize]
            .controller
            .map_or(PLAYER_NONE, |p| p.id())
    }

    pub(crate) fn handler_of(&self, e: EffectId) -> CardId {
        self.effect_get_handler(e)
            .expect("an effect on a chain has a handler")
    }

    fn has_relation(&self, card: CardId, ch: &Chain) -> bool {
        self.cards[card.0 as usize]
            .relate_effect
            .contains(&(ch.triggering_effect, ch.chain_id))
    }

    fn create_relation(&mut self, card: CardId, ch: &Chain) {
        self.cards[card.0 as usize]
            .relate_effect
            .insert((ch.triggering_effect, ch.chain_id));
    }

    fn player_after(player: u8) -> Player {
        Player::from_id(1 - player.min(1)).expect("a player")
    }

    /// Upstream: `effect::is_condition_check`.
    pub(crate) fn effect_is_condition_check(
        &mut self,
        e: EffectId,
        player: u8,
        evt: &TEvent,
    ) -> bool {
        let handler = self.handler_of(e);
        let kind = u64::from(self.effects[e.0 as usize].kind);
        let k = &self.cards[handler.0 as usize];
        if kind & c::EFFECT_TYPE_ACTIVATE == 0
            && u64::from(k.location) & (c::LOCATION_ONFIELD | c::LOCATION_REMOVED) != 0
            && k.position & c::POS_FACEUP as u32 == 0
        {
            return false;
        }
        if !self.effect_in_symbolic_mzone_range(e, handler) {
            return false;
        }
        let condition = self.effects[e.0 as usize].condition;
        if condition == 0 {
            return true;
        }
        let (old_effect, old_player) = (self.core.reason_effect, self.core.reason_player);
        self.core.reason_effect = Some(e);
        self.core.reason_player = player;
        let result = self.check_event_function(condition, e, player, evt, None);
        self.core.reason_effect = old_effect;
        self.core.reason_player = old_player;
        result
    }

    /// Upstream: `effect::is_chainable`.
    pub(crate) fn effect_is_chainable(&mut self, e: EffectId, player: u8) -> bool {
        let (kind, flags, flag2) = {
            let d = &self.effects[e.0 as usize];
            (u64::from(d.kind), d.flag[0], d.flag[1])
        };
        if kind & c::EFFECT_TYPE_ACTIONS == 0 {
            return false;
        }
        let speed = self.effect_get_speed(e);
        if kind & c::EFFECT_TYPE_ACTIVATE != 0 && speed <= 1 && flag2 & eflag::FLAG2_COF == 0 {
            return false;
        }
        if let Some(last) = self
            .core
            .chains
            .current_chain
            .last()
            .map(|ch| ch.triggering_effect)
        {
            let last_speed = self.effect_get_speed(last);
            let handler = self.handler_of(e);
            if flags & eflag::FIELD_ONLY == 0
                && kind & c::EFFECT_TYPE_TRIGGER_O != 0
                && u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND
            {
                if last_speed > 2 {
                    return false;
                }
            } else if speed < last_speed {
                return false;
            }
        }
        let limits: Vec<crate::processor::ChainLimit> = self
            .core
            .chains
            .chain_limit
            .iter()
            .chain(&self.core.chains.chain_limit_p)
            .copied()
            .collect();
        for lim in limits {
            let args = [
                crate::effects::CArg::Effect(Some(e)),
                crate::effects::CArg::Int(i64::from(lim.player)),
                crate::effects::CArg::Int(i64::from(player)),
            ];
            if !self.check_condition_args(lim.function, &args) {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::check_trigger_effect`.
    fn check_trigger_effect(&self, ch: &Chain) -> bool {
        let e = ch.triggering_effect;
        let handler = self.handler_of(e);
        let (kind, code) = {
            let d = &self.effects[e.0 as usize];
            (u64::from(d.kind), u64::from(d.code))
        };
        if self.field.is_flag(c::DUEL_TRIGGER_ONLY_IN_LOCATION) {
            return self.has_relation(handler, ch);
        }
        if kind & c::EFFECT_TYPE_FIELD != 0 && !self.has_relation(handler, ch) {
            return false;
        }
        if code == c::EVENT_FLIP && u64::from(self.infos.phase) == c::PHASE_DAMAGE {
            return true;
        }
        if self.field.is_flag(c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE) {
            return true;
        }
        let k = &self.cards[handler.0 as usize];
        let loc = u64::from(k.location);
        if loc & c::LOCATION_DECK != 0 && u64::from(ch.triggering_location) != c::LOCATION_DECK {
            return false;
        }
        if u64::from(ch.triggering_location)
            & (c::LOCATION_DECK | c::LOCATION_HAND | c::LOCATION_EXTRA)
            != 0
            && u64::from(ch.triggering_position) & c::POS_FACEDOWN != 0
        {
            return true;
        }
        loc & (c::LOCATION_DECK | c::LOCATION_HAND | c::LOCATION_EXTRA) == 0
            || k.position & c::POS_FACEUP as u32 != 0
    }

    /// The chain option the `QuickEffect` window lists for a quick effect.
    fn push_quick_option(&mut self, e: EffectId, evt: crate::chain::TEvent, priority: Player) {
        let handler = self.handler_of(e);
        let mut ch = Chain::new(e);
        ch.flag = 0;
        ch.chain_id = u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
        ch.evt = evt;
        self.chain_set_triggering_state(&mut ch, handler);
        ch.triggering_player = priority.id();
        self.core.chains.select_chains.push(ch);
    }

    /// Upstream: `field::check_nonpublic_trigger`.
    fn check_nonpublic_trigger(&mut self, ch: &mut Chain) -> bool {
        let e = ch.triggering_effect;
        let handler = self.handler_of(e);
        let (kind, flags, range) = {
            let d = &self.effects[e.0 as usize];
            (u64::from(d.kind), d.flag[0], u64::from(d.range))
        };
        if flags & eflag::FIELD_ONLY == 0
            && ((kind & c::EFFECT_TYPE_SINGLE != 0
                && flags & eflag::SINGLE_RANGE == 0
                && self.has_relation(handler, ch)
                && u64::from(ch.triggering_location) & (c::LOCATION_HAND | c::LOCATION_DECK) != 0)
                || range & (c::LOCATION_HAND | c::LOCATION_DECK) != 0)
        {
            ch.flag |= CHAIN_HAND_TRIGGER;
            self.core.triggers.new_ochain_h.push(ch.clone());
            if !self.field.is_flag(c::DUEL_TCG_SEGOC_NONPUBLIC) {
                let k = &self.cards[handler.0 as usize];
                let hidden_hand = u64::from(ch.triggering_location) == c::LOCATION_HAND
                    && k.position & c::POS_FACEDOWN as u32 != 0;
                let out_of_range = range != 0
                    && !self.effect_in_range_of_chain(e, u64::from(ch.triggering_location));
                if hidden_hand
                    || u64::from(ch.triggering_location) == c::LOCATION_DECK
                    || out_of_range
                {
                    return false;
                }
            }
        }
        true
    }

    /// Upstream: `field::check_spself_from_hand_trigger`.
    fn check_spself_from_hand_trigger(&self, ch: &Chain) -> bool {
        let e = ch.triggering_effect;
        let tp = ch.triggering_player;
        if u64::from(self.effects[e.0 as usize].status) & c::EFFECT_STATUS_SUMMON_SELF != 0
            && ch.flag & CHAIN_HAND_TRIGGER != 0
        {
            return !self.core.chains.current_chain.iter().any(|other| {
                other.triggering_player == tp
                    && u64::from(self.effects[other.triggering_effect.0 as usize].status)
                        & c::EFFECT_STATUS_SUMMON_SELF
                        != 0
                    && other.flag & CHAIN_HAND_TRIGGER != 0
            });
        }
        true
    }

    /// The TCG "SEGOC" rule: only the chains of the first event stay selectable.
    fn segoc_first_trigger(&mut self) {
        if !self.field.is_flag(c::DUEL_TCG_SEGOC_FIRSTTRIGGER) {
            return;
        }
        self.core.chains.select_chains.sort_by_key(|ch| ch.event_id);
        let first = self.core.chains.select_chains[0].event_id;
        self.core
            .chains
            .select_chains
            .retain(|ch| ch.event_id == first);
    }

    /// The `update_triggering_state` lambda of `PointEvent` steps 2 and 4: runs at most once.
    fn refresh_pending_trigger(&mut self, clit: &mut Chain, handler: CardId, updated: &mut bool) {
        if !*updated {
            *updated = true;
            self.chain_set_triggering_state(clit, handler);
        }
    }

    /// Upstream: `field::process(Processors::PointEvent&)`.
    pub(super) fn point_event(
        &mut self,
        skip_trigger: bool,
        skip_freechain: bool,
        skip_new: bool,
        state: PointStep,
    ) -> Flow {
        let private_knowledge = self.field.is_flag(c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE);
        match state {
            PointStep::Begin => {
                self.core.chains.select_chains.clear();
                let moved = std::mem::take(&mut self.events.instant_event);
                self.events.point_event.extend(moved);
                if skip_trigger {
                    return Flow::Jump(7);
                }
                let mut fchain = std::mem::take(&mut self.core.triggers.new_fchain);
                fchain.append(&mut self.core.triggers.new_fchain_s);
                self.core.triggers.new_fchain_s = fchain;
                let mut ochain = std::mem::take(&mut self.core.triggers.new_ochain);
                ochain.append(&mut self.core.triggers.new_ochain_s);
                self.core.triggers.new_ochain_s = ochain;
                let delayed = std::mem::take(&mut self.events.delayed_activate_event);
                self.events.full_event.extend(delayed);
                self.core.triggers.delayed_quick =
                    std::mem::take(&mut self.core.triggers.delayed_quick_tmp);
                self.core.current_player = Some(self.infos.turn_player);
                Flow::goto(PointStep::Forced)
            }
            PointStep::Gate => Flow::Next,
            PointStep::Forced => {
                // forced triggers
                self.core.chains.select_chains.clear();
                let current = self.core.current_player.map_or(PLAYER_NONE, |p| p.id());
                let pending = std::mem::take(&mut self.core.triggers.new_fchain_s);
                let mut kept = Vec::with_capacity(pending.len());
                for mut clit in pending {
                    let e = clit.triggering_effect;
                    let handler = self.handler_of(e);
                    let mut updated = false;
                    if self.has_relation(handler, &clit) {
                        self.refresh_pending_trigger(&mut clit, handler, &mut updated);
                    }
                    let controller = self.controller_id(handler);
                    if clit.triggering_player != controller
                        && self.effects[e.0 as usize].flag[0] & eflag::EVENT_PLAYER == 0
                    {
                        clit.triggering_player = controller;
                        self.refresh_pending_trigger(&mut clit, handler, &mut updated);
                    }
                    let tp = clit.triggering_player;
                    let in_hand =
                        u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND;
                    let evt = clit.evt.clone();
                    if (!clit.was_just_sent || in_hand)
                        && self.check_trigger_effect(&clit)
                        && self.effect_is_chainable(e, tp)
                        && self.effect_is_activateable(
                            e,
                            tp,
                            &evt,
                            [true, false, false, private_knowledge, private_knowledge],
                        )
                    {
                        if tp == current {
                            self.core.chains.select_chains.push(clit.clone());
                        }
                        kept.push(clit);
                    } else {
                        self.effects[e.0 as usize].active_type = 0;
                    }
                }
                self.core.triggers.new_fchain_s = kept;
                if self.core.chains.select_chains.is_empty() {
                    self.set_returns_i32(-1);
                } else {
                    self.segoc_first_trigger();
                    if self.core.chains.select_chains.len() == 1 {
                        self.set_returns_i32(0);
                    } else {
                        let player = self.core.current_player.expect("a current player");
                        self.proc.emplace(Unit::SelectChain {
                            player,
                            spe_count: 0x7f,
                            forced: true,
                        });
                    }
                }
                Flow::Next
            }
            PointStep::ForcedAnswer => {
                let ret = self.returns_i32();
                if ret == -1 {
                    if self.core.triggers.new_fchain_s.is_empty() {
                        self.core.current_player = Some(self.infos.turn_player);
                        return Flow::Next;
                    }
                    self.core.current_player = Some(self.infos.turn_player.opponent());
                    return Flow::goto(PointStep::Forced);
                }
                let newchain = self
                    .core
                    .chains
                    .select_chains
                    .remove(usize::try_from(ret).expect("a selected index"));
                let (e, chain_id) = (newchain.triggering_effect, newchain.chain_id);
                let handler = self.handler_of(e);
                self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                self.effect_dec_count(e, newchain.triggering_player);
                self.core.chains.new_chains.push(newchain);
                self.proc.emplace(Unit::AddChain);
                self.core
                    .triggers
                    .new_fchain_s
                    .retain(|ch| ch.chain_id != chain_id);
                Flow::goto(PointStep::Forced)
            }
            PointStep::Optional => {
                // optional triggers
                self.core.chains.select_chains.clear();
                let current = self.core.current_player.map_or(PLAYER_NONE, |p| p.id());
                let pending = std::mem::take(&mut self.core.triggers.new_ochain_s);
                let mut kept = Vec::with_capacity(pending.len());
                for mut clit in pending {
                    let e = clit.triggering_effect;
                    let handler = self.handler_of(e);
                    let mut updated = false;
                    if self.has_relation(handler, &clit) {
                        self.refresh_pending_trigger(&mut clit, handler, &mut updated);
                    }
                    let (kind, flags, range) = {
                        let d = &self.effects[e.0 as usize];
                        (u64::from(d.kind), d.flag[0], u64::from(d.range))
                    };
                    let in_hand =
                        u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND;
                    if flags & eflag::FIELD_ONLY == 0
                        && kind & c::EFFECT_TYPE_FIELD != 0
                        && range & c::LOCATION_HAND != 0
                        && in_hand
                    {
                        let controller = self.controller_id(handler);
                        let evt = clit.evt.clone();
                        if !self.has_relation(handler, &clit)
                            && self.effect_is_condition_check(e, controller, &evt)
                        {
                            self.create_relation(handler, &clit);
                        }
                        self.effect_set_activate_location(e);
                        clit.triggering_player = controller;
                        self.refresh_pending_trigger(&mut clit, handler, &mut updated);
                    }
                    let controller = self.controller_id(handler);
                    if clit.triggering_player != controller && flags & eflag::EVENT_PLAYER == 0 {
                        clit.triggering_player = controller;
                        self.refresh_pending_trigger(&mut clit, handler, &mut updated);
                    }
                    let tp = clit.triggering_player;
                    let in_hand =
                        u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND;
                    let evt = clit.evt.clone();
                    let allowed = (!clit.was_just_sent || in_hand)
                        && (private_knowledge || self.check_nonpublic_trigger(&mut clit))
                        && self.check_trigger_effect(&clit)
                        && self.effect_is_chainable(e, tp)
                        && self.effect_is_activateable(
                            e,
                            tp,
                            &evt,
                            [true, false, false, private_knowledge, private_knowledge],
                        )
                        && self.check_spself_from_hand_trigger(&clit);
                    if allowed {
                        if tp == current {
                            self.core.chains.select_chains.push(clit.clone());
                        }
                        kept.push(clit);
                    } else {
                        self.effects[e.0 as usize].active_type = 0;
                    }
                }
                self.core.triggers.new_ochain_s = kept;
                if self.core.chains.select_chains.is_empty() {
                    self.set_returns_i32(-2);
                    return Flow::goto(PointStep::OptionalAnswer);
                }
                if self.field.is_flag(c::DUEL_TCG_SEGOC_NONPUBLIC) {
                    self.core.triggers.new_ochain_h.clear();
                }
                self.segoc_first_trigger();
                let player = self.core.current_player.expect("a current player");
                if self.core.chains.select_chains.len() == 1
                    && self.core.chains.current_chain.is_empty()
                {
                    let handler =
                        self.handler_of(self.core.chains.select_chains[0].triggering_effect);
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player,
                        description: 221,
                        card: handler,
                    });
                    return Flow::Next;
                }
                self.proc.emplace(Unit::SelectChain {
                    player,
                    spe_count: 0x7f,
                    forced: false,
                });
                Flow::goto(PointStep::OptionalAnswer)
            }
            PointStep::OptionalCount => {
                let ret = self.returns_i32();
                self.set_returns_i32(ret - 1);
                Flow::Next
            }
            PointStep::OptionalAnswer => {
                let ret = self.returns_i32();
                if ret == -2 || (ret == -1 && !self.field.is_flag(c::DUEL_TCG_SEGOC_FIRSTTRIGGER)) {
                    let refused: Vec<(EffectId, u16)> = self
                        .core
                        .chains
                        .select_chains
                        .iter()
                        .map(|ch| (ch.triggering_effect, ch.chain_id))
                        .collect();
                    for (e, id) in refused {
                        self.effects[e.0 as usize].active_type = 0;
                        self.core
                            .triggers
                            .new_ochain_s
                            .retain(|ch| ch.chain_id != id);
                    }
                    if self.core.triggers.new_ochain_s.is_empty() {
                        self.core.current_player = Some(self.infos.turn_player);
                        return Flow::goto(PointStep::Clear);
                    }
                    self.core.current_player = Some(self.infos.turn_player.opponent());
                    return Flow::goto(PointStep::Optional);
                }
                if ret == -1 {
                    let discarded = self.core.chains.select_chains[0].event_id;
                    let current = self.core.current_player.map_or(PLAYER_NONE, |p| p.id());
                    self.core.triggers.new_ochain_s.retain(|ch| {
                        !(ch.event_id == discarded && ch.triggering_player == current)
                    });
                    return Flow::goto(PointStep::Optional);
                }
                let newchain = self
                    .core
                    .chains
                    .select_chains
                    .remove(usize::try_from(ret).expect("a selected index"));
                let (e, chain_id) = (newchain.triggering_effect, newchain.chain_id);
                let handler = self.handler_of(e);
                self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                self.effect_dec_count(e, newchain.triggering_player);
                self.core.chains.new_chains.push(newchain);
                self.proc.emplace(Unit::AddChain);
                self.core
                    .triggers
                    .new_ochain_s
                    .retain(|ch| ch.chain_id != chain_id);
                self.core
                    .triggers
                    .new_ochain_h
                    .retain(|ch| ch.chain_id != chain_id);
                Flow::goto(PointStep::Optional)
            }
            PointStep::Clear => {
                self.core.chains.select_chains.clear();
                Flow::Next
            }
            PointStep::Ignition => {
                // Upstream step 8: the obsolete-ignition ruling. With `DUEL_OCG_OBSOLETE_IGNITION`
                // an ignition effect becomes a free-chain candidate after the chain that just
                // ended (or after a summon the turn player caused); with
                // `DUEL_TCG_FAST_EFFECT_IGNITION` after any point event with an empty chain,
                // wherever the handler is.
                let obsolete = self.field.is_flag(c::DUEL_OCG_OBSOLETE_IGNITION);
                let fast = self.field.is_flag(c::DUEL_TCG_FAST_EFFECT_IGNITION);
                let in_main = self.infos.phase == c::PHASE_MAIN1 as u32
                    || self.infos.phase == c::PHASE_MAIN2 as u32;
                if !skip_freechain && (obsolete || fast) && in_main {
                    let chain_end = self.check_event(c::EVENT_CHAIN_END as u32).is_some();
                    let tp = self.infos.turn_player.id();
                    // upstream keeps the first summon event found and checks its reason player
                    let summoned = [
                        c::EVENT_SUMMON_SUCCESS,
                        c::EVENT_SPSUMMON_SUCCESS,
                        c::EVENT_FLIP_SUMMON_SUCCESS,
                    ]
                    .iter()
                    .find_map(|&code| self.check_event(code as u32))
                    .is_some_and(|e| e.reason_player == tp);
                    if self.core.chains.current_chain.is_empty() && (fast || chain_end || summoned)
                    {
                        let mut base = Chain::new(EffectId(0));
                        base.triggering_player = tp;
                        base.evt.event_player = c::PLAYER_NONE as u8;
                        base.evt.reason_player = c::PLAYER_NONE as u8;
                        let ignition: Vec<(u32, EffectId)> = self.field.effects.ignition.0.clone();
                        for (code, e) in ignition {
                            base.evt.event_code = code;
                            let handler = self.handler_of(e);
                            let eligible = fast
                                || u64::from(self.cards[handler.0 as usize].location)
                                    == c::LOCATION_MZONE;
                            if eligible
                                && self.effect_is_chainable(e, tp)
                                && self.effect_is_activateable(e, tp, &base.evt, [false; 5])
                            {
                                base.chain_id = u16::try_from(self.field.next_field_id() & 0xffff)
                                    .expect("masked");
                                base.triggering_effect = e;
                                self.chain_set_triggering_state(&mut base, handler);
                                self.core
                                    .triggers
                                    .ignition_priority_chains
                                    .push(base.clone());
                            }
                        }
                    }
                }
                Flow::Next
            }
            PointStep::Chain => {
                self.core.triggers.priorities = [false; 2];
                if self.core.chains.current_chain.is_empty() {
                    if !self.core.adjust.hand_adjusted {
                        let tp = self.infos.turn_player;
                        let priority_player = if self.field.is_flag(c::DUEL_INVERTED_QUICK_PRIORITY)
                        {
                            tp.opponent()
                        } else {
                            tp
                        };
                        self.proc.emplace(Unit::QuickEffect {
                            skip_freechain,
                            priority_player,
                            is_opponent: false,
                        });
                    }
                } else {
                    let last = self
                        .core
                        .chains
                        .current_chain
                        .last()
                        .expect("a chain")
                        .triggering_player;
                    self.proc.emplace(Unit::QuickEffect {
                        skip_freechain,
                        priority_player: Self::player_after(last),
                        is_opponent: false,
                    });
                }
                Flow::Next
            }
            PointStep::Cleanup => {
                self.core.triggers.new_ochain_h.clear();
                self.events.full_event.clear();
                self.core.triggers.delayed_quick.clear();
                self.clear_chain_limit();
                if self.core.chains.current_chain.is_empty() {
                    let moved = std::mem::take(&mut self.events.point_event);
                    self.events.used_event.extend(moved);
                    self.reset_chain();
                    self.set_returns_i32(0);
                } else {
                    let chained: Vec<CardId> = self
                        .core
                        .chains
                        .current_chain
                        .iter()
                        .map(|ch| self.handler_of(ch.triggering_effect))
                        .collect();
                    for h in chained {
                        self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                    }
                    self.proc.emplace(Unit::SolveChain {
                        skip_trigger,
                        skip_freechain,
                        skip_new,
                    });
                }
                if self.core.battle.set_forced_attack {
                    self.core.battle.set_forced_attack = false;
                    self.proc.emplace(Unit::ForcedBattle { backup_phase: 0 });
                }
                Flow::Done
            }
            PointStep::FreeChainA | PointStep::FreeChainB => {
                // Upstream steps 30 / 32: the continuous `EVENT_FREE_CHAIN` effects of the turn player, then of the opponent.
                let check_player = if state == PointStep::FreeChainA {
                    self.infos.turn_player
                } else {
                    self.infos.turn_player.opponent()
                };
                self.core.triggers.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                let nil_event = self.core.triggers.nil_event.clone();
                self.core.chains.select_chains.clear();
                self.core.triggers.spe_effect[usize::from(check_player.id())] = 0;
                for e in self
                    .field
                    .effects
                    .continuous
                    .range(c::EVENT_FREE_CHAIN as u32)
                {
                    if self.effect_handler_player(e) == check_player.id()
                        && self.effect_is_activateable(e, check_player.id(), &nil_event, [false; 5])
                    {
                        self.core.chains.select_chains.push(Chain::new(e));
                        self.core.triggers.spe_effect[usize::from(check_player.id())] += 1;
                    }
                }
                if self.core.chains.select_chains.is_empty() {
                    return if state == PointStep::FreeChainA {
                        Flow::goto(PointStep::FreeChainB)
                    } else {
                        Flow::Restart
                    };
                }
                let spe_count =
                    u8::try_from(self.core.triggers.spe_effect[usize::from(check_player.id())])
                        .unwrap_or(u8::MAX);
                self.proc.emplace(Unit::SelectChain {
                    player: check_player,
                    spe_count,
                    forced: false,
                });
                Flow::Next
            }
            PointStep::FreeChainAnswerA | PointStep::FreeChainAnswerB => {
                if self.returns_i32() == -1 {
                    return if state == PointStep::FreeChainAnswerB {
                        Flow::Restart
                    } else {
                        Flow::Next
                    };
                }
                let sel = usize::try_from(self.returns_i32()).expect("a selected index");
                let e = self.core.chains.select_chains[sel].triggering_effect;
                self.core.chains.select_chains.clear();
                let (player, evt) = (
                    self.effect_handler_player(e),
                    self.core.triggers.nil_event.clone(),
                );
                self.solve_continuous_effect(player, e, evt);
                if state == PointStep::FreeChainAnswerA {
                    Flow::goto(PointStep::FreeChainA)
                } else {
                    Flow::goto(PointStep::FreeChainB)
                }
            }
            PointStep::Finish => Flow::Next,
        }
    }

    /// Upstream: `field::process(Processors::QuickEffect&)`.
    pub(super) fn quick_effect(
        &mut self,
        skip_freechain: bool,
        priority: Player,
        is_opponent: &mut bool,
        state: QuickStep,
    ) -> Flow {
        match state {
            QuickStep::Begin => {
                let check_player = if *is_opponent {
                    self.infos.turn_player.opponent()
                } else {
                    self.infos.turn_player
                };
                self.core.chains.select_chains.clear();
                let pending = std::mem::take(&mut self.core.triggers.quick_f_chain);
                let mut kept = Vec::with_capacity(pending.len());
                for (e, ch) in pending {
                    let handler = self.handler_of(e);
                    let tp = ch.triggering_player;
                    if self.effect_is_chainable(e, tp)
                        && self.effect_check_count_limit(e, tp)
                        && self.has_relation(handler, &ch)
                    {
                        if tp == check_player.id() {
                            self.core.chains.select_chains.push(ch.clone());
                        }
                        kept.push((e, ch));
                    }
                }
                self.core.triggers.quick_f_chain = kept;
                match self.core.chains.select_chains.len() {
                    0 => self.set_returns_i32(-1),
                    1 => self.set_returns_i32(0),
                    _ => self.proc.emplace(Unit::SelectChain {
                        player: check_player,
                        spe_count: 0,
                        forced: true,
                    }),
                }
                Flow::Next
            }
            QuickStep::Choose => {
                let ret = self.returns_i32();
                if ret == -1 {
                    if !self.core.triggers.quick_f_chain.is_empty() {
                        *is_opponent = true;
                        return Flow::Restart;
                    }
                    if let Some(last) = self
                        .core
                        .chains
                        .new_chains
                        .last()
                        .map(|ch| ch.triggering_player)
                    {
                        self.proc.emplace(Unit::AddChain);
                        self.proc.emplace(Unit::QuickEffect {
                            skip_freechain: false,
                            priority_player: Self::player_after(last),
                            is_opponent: false,
                        });
                        self.core.triggers.priorities = [false; 2];
                        return Flow::Done;
                    }
                    return Flow::Next;
                }
                let newchain = self
                    .core
                    .chains
                    .select_chains
                    .remove(usize::try_from(ret).expect("a selected index"));
                let e = newchain.triggering_effect;
                let handler = self.handler_of(e);
                self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                self.effect_dec_count(e, newchain.triggering_player);
                self.core.chains.new_chains.push(newchain);
                self.core.triggers.quick_f_chain.retain(|(k, _)| *k != e);
                Flow::Restart
            }
            QuickStep::Gate => {
                // Upstream: the ignition-priority chains of `PointEvent` step 8 head the window.
                if !self.core.triggers.ignition_priority_chains.is_empty() {
                    let mut taken =
                        std::mem::take(&mut self.core.triggers.ignition_priority_chains);
                    std::mem::swap(&mut taken, &mut self.core.chains.select_chains);
                    self.core.triggers.ignition_priority_chains = taken;
                }
                // activate and quick effects keyed by a raised event
                let raised: Vec<crate::chain::TEvent> = self
                    .events
                    .point_event
                    .iter()
                    .chain(self.events.instant_event.iter())
                    .cloned()
                    .collect();
                for ev in &raised {
                    let activates: Vec<EffectId> = self.field.effects.activate.range(ev.event_code);
                    for e in activates {
                        self.effect_set_activate_location(e);
                        if self.effects[e.0 as usize].flag[0] & eflag::DELAY == 0
                            && self.effect_is_chainable(e, priority.id())
                            && self.effect_is_activateable(e, priority.id(), ev, [false; 5])
                        {
                            self.push_quick_option(e, ev.clone(), priority);
                        }
                    }
                    let quick: Vec<EffectId> = self.field.effects.quick_o.range(ev.event_code);
                    for e in quick {
                        self.effect_set_activate_location(e);
                        if self.effects[e.0 as usize].flag[0] & eflag::DELAY == 0
                            && self.effect_is_chainable(e, priority.id())
                            && self.effect_is_activateable(e, priority.id(), ev, [false; 5])
                        {
                            self.push_quick_option(e, ev.clone(), priority);
                        }
                    }
                }
                // hand and deck triggers whose card has not shown itself yet
                let hand_chains = self.core.triggers.new_ochain_h.clone();
                for (idx, mut ch) in hand_chains.into_iter().enumerate() {
                    let e = ch.triggering_effect;
                    let handler = self.handler_of(e);
                    let (kind, flags, range) = {
                        let d = &self.effects[e.0 as usize];
                        (u64::from(d.kind), d.flag[0], u64::from(d.range))
                    };
                    if flags & eflag::FIELD_ONLY == 0
                        && kind & c::EFFECT_TYPE_FIELD != 0
                        && range & c::LOCATION_HAND != 0
                        && u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND
                    {
                        let controller = self.controller_id(handler);
                        if !self.has_relation(handler, &ch)
                            && self.effect_is_condition_check(e, controller, &ch.evt)
                        {
                            self.create_relation(handler, &ch);
                        }
                        self.effect_set_activate_location(e);
                        ch.triggering_player = controller;
                        self.chain_set_triggering_state(&mut ch, handler);
                        self.core.triggers.new_ochain_h[idx] = ch.clone();
                    }
                    let k = &self.cards[handler.0 as usize];
                    let facedown_hand = u64::from(ch.triggering_location) == c::LOCATION_HAND
                        && k.position & c::POS_FACEDOWN as u32 != 0;
                    let chaining = k.status & c::STATUS_CHAINING as u32 != 0;
                    if ch.triggering_player == priority.id()
                        && !chaining
                        && (facedown_hand || u64::from(ch.triggering_location) == c::LOCATION_DECK)
                        && self.has_relation(handler, &ch)
                        && self.effect_is_chainable(e, priority.id())
                        && self.effect_is_activateable(
                            e,
                            priority.id(),
                            &ch.evt.clone(),
                            [true, false, false, false, false],
                        )
                        && self.check_spself_from_hand_trigger(&ch)
                    {
                        self.core.chains.select_chains.push(ch);
                    }
                }
                // delayed activate effects
                let full: Vec<crate::chain::TEvent> = self.events.full_event.clone();
                for ev in &full {
                    let activates: Vec<EffectId> = self.field.effects.activate.range(ev.event_code);
                    for e in activates {
                        self.effect_set_activate_location(e);
                        if self.effects[e.0 as usize].flag[0] & eflag::DELAY != 0
                            && self.effect_is_chainable(e, priority.id())
                            && self.effect_is_activateable(e, priority.id(), ev, [false; 5])
                        {
                            self.push_quick_option(e, ev.clone(), priority);
                        }
                    }
                }
                // delayed quick effects
                let delayed: Vec<(EffectId, crate::chain::TEvent)> =
                    self.core.triggers.delayed_quick.clone();
                for (e, evt) in delayed {
                    self.effect_set_activate_location(e);
                    if self.effect_is_chainable(e, priority.id())
                        && self.effect_is_activateable(
                            e,
                            priority.id(),
                            &evt,
                            [true, false, false, false, false],
                        )
                    {
                        self.push_quick_option(e, evt, priority);
                    }
                }
                let p = usize::from(priority.id());
                self.core.triggers.spe_effect[p] =
                    i32::try_from(self.core.chains.select_chains.len()).expect("small");
                if !skip_freechain {
                    self.core.triggers.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                    let nil_event = self.core.triggers.nil_event.clone();
                    let activates: Vec<EffectId> = self
                        .field
                        .effects
                        .activate
                        .range(c::EVENT_FREE_CHAIN as u32);
                    for e in activates {
                        self.effect_set_activate_location(e);
                        if self.effect_is_chainable(e, priority.id())
                            && self.effect_is_activateable(e, priority.id(), &nil_event, [false; 5])
                        {
                            self.push_quick_option(e, nil_event.clone(), priority);
                            if self.check_hint_timing(e)
                                || self.check_cteffect_hint(e, priority.id())
                            {
                                self.core.triggers.spe_effect[p] += 1;
                            }
                        }
                    }
                    let quick: Vec<EffectId> =
                        self.field.effects.quick_o.range(c::EVENT_FREE_CHAIN as u32);
                    for e in quick {
                        self.effect_set_activate_location(e);
                        if self.effect_is_chainable(e, priority.id())
                            && self.effect_is_activateable(e, priority.id(), &nil_event, [false; 5])
                        {
                            self.push_quick_option(e, nil_event.clone(), priority);
                            if self.check_hint_timing(e) {
                                self.core.triggers.spe_effect[p] += 1;
                            }
                        }
                    }
                }
                let attack_timing =
                    (self.core.hint_timing[0] | self.core.hint_timing[1]) & timing::ATTACK != 0;
                if !self.core.chains.current_chain.is_empty() || attack_timing {
                    self.core.triggers.spe_effect[p] =
                        i32::try_from(self.core.chains.select_chains.len()).expect("small");
                }
                let spe_count = u8::try_from(self.core.triggers.spe_effect[p]).unwrap_or(u8::MAX);
                self.proc.emplace(Unit::SelectChain {
                    player: priority,
                    spe_count,
                    forced: false,
                });
                Flow::Next
            }
            QuickStep::Run => {
                let ret = self.returns_i32();
                if !self.core.chains.select_chains.is_empty() && ret != -1 {
                    let newchain = self
                        .core
                        .chains
                        .select_chains
                        .remove(usize::try_from(ret).expect("a selected index"));
                    let e = newchain.triggering_effect;
                    self.core
                        .triggers
                        .delayed_quick
                        .retain(|(de, devt)| !(*de == e && *devt == newchain.evt));
                    self.core.chains.new_chains.push(newchain);
                    let handler = self.handler_of(e);
                    self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                    self.effect_dec_count(e, priority.id());
                    self.proc.emplace(Unit::AddChain);
                    self.proc.emplace(Unit::QuickEffect {
                        skip_freechain: false,
                        priority_player: priority.opponent(),
                        is_opponent: false,
                    });
                    self.core.triggers.priorities = [false; 2];
                } else {
                    self.core.triggers.priorities[usize::from(priority.id())] = true;
                    if !self.core.triggers.priorities[0] || !self.core.triggers.priorities[1] {
                        self.proc.subunits.push(Frame {
                            unit: Unit::QuickEffect {
                                skip_freechain,
                                priority_player: priority.opponent(),
                                is_opponent: false,
                            },
                            step: super::Step::index(super::QuickStep::Choose),
                        });
                    } else {
                        self.core.hint_timing[0] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
                        self.core.hint_timing[1] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
                    }
                }
                self.core.chains.select_chains.clear();
                Flow::Done
            }
            QuickStep::Finish => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::SelectChain&)`.
    pub(super) fn select_chain(
        &mut self,
        player: Player,
        spe_count: u8,
        forced: bool,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.set_returns_i32(-1);
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                if self.core.chains.select_chains.is_empty() {
                    self.set_returns_i32(-1);
                } else if forced {
                    self.set_returns_i32(0);
                } else {
                    let act = !self
                        .core
                        .chains
                        .current_chain
                        .iter()
                        .any(|ch| ch.triggering_player == 1);
                    self.set_returns_i32(if act { 0 } else { -1 });
                }
                return Flow::Done;
            }
            let mut chains = std::mem::take(&mut self.core.chains.select_chains);
            chains.sort_by_key(|ch| self.effects[ch.triggering_effect.0 as usize].id);
            self.core.chains.select_chains = chains;
            let timing = self.core.hint_timing;
            let p = usize::from(player.id());
            let options: Vec<(u32, CardId, u64, u8)> = self
                .core
                .chains
                .select_chains
                .iter()
                .map(|ch| {
                    let d = &self.effects[ch.triggering_effect.0 as usize];
                    let mode = self.effect_get_client_mode(ch.triggering_effect);
                    let handler = self
                        .effect_get_handler(ch.triggering_effect)
                        .expect("a chain option has a handler");
                    (
                        self.cards[handler.0 as usize].data.code,
                        handler,
                        d.description,
                        mode,
                    )
                })
                .collect();
            let cards = &self.cards;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_CHAIN as u8)
                    .u8(player.id())
                    .u8(spe_count)
                    .u8(u8::from(forced));
                w.u32(timing[p])
                    .u32(timing[1 - p])
                    .u32(options.len() as u32);
                for (code, handler, description, mode) in &options {
                    w.u32(*code);
                    cards[handler.0 as usize].write_info_location(w);
                    w.u64(*description).u8(*mode);
                }
            });
            Flow::Next
        } else {
            let ret = self.returns_i32();
            if !forced && ret == -1 {
                return Flow::Done;
            }
            if usize::try_from(ret).map_or(true, |i| i >= self.core.chains.select_chains.len()) {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            Flow::Done
        }
    }

    /// Upstream: `field::process(Processors::SelectEffectYesNo&)`.
    pub(super) fn select_effect_yes_no(
        &mut self,
        player: Player,
        description: u64,
        card: CardId,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                self.set_returns_i32(1);
                return Flow::Done;
            }
            let k = &self.cards[card.0 as usize];
            let code = k.data.code;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_EFFECTYN as u8).u8(player.id()).u32(code);
                k.write_info_location(w);
                w.u64(description);
            });
            self.set_returns_i32(-1);
            Flow::Next
        } else {
            let ret = self.returns_i32();
            if ret != 0 && ret != 1 {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            Flow::Done
        }
    }

    /// Upstream: `field::process(Processors::SelectYesNo&)`.
    /// Upstream: `field::process(Processors::SelectOption&)`.
    pub(super) fn select_option(&mut self, player: Player, state: PromptState) -> Flow {
        if state == PromptState::Ask {
            self.set_returns_i32(-1);
            if self.core.selection.select_options.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                self.set_returns_i32(0);
                return Flow::Done;
            }
            let options = self.core.selection.select_options.clone();
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_OPTION as u8)
                    .u8(player.id())
                    .u8(options.len() as u8);
                for o in &options {
                    w.u64(*o);
                }
            });
            Flow::Next
        } else {
            let ret = self.returns_i32();
            if ret < 0 || ret as usize >= self.core.selection.select_options.len() {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            Flow::Done
        }
    }

    pub(super) fn select_yes_no(
        &mut self,
        player: Player,
        description: u64,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                self.set_returns_i32(1);
                return Flow::Done;
            }
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_YESNO as u8)
                    .u8(player.id())
                    .u64(description);
            });
            self.set_returns_i32(-1);
            Flow::Next
        } else {
            let ret = self.returns_i32();
            if ret != 0 && ret != 1 {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            Flow::Done
        }
    }
}
