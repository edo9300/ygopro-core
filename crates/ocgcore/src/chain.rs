//! Chains and effect activation. Upstream: `struct chain`, `struct tevent`, `effect::is_activateable`
//! and its helpers, `field::raise_event`, `process_instant_event`, and the processor units
//! `AddChain`, `SolveChain`, `ExecuteCost`, `ExecuteTarget`, `ExecuteOperation`.
//!
//! Ported so far (see `PORT_STATUS.md`): ignition effects with condition, cost and operation.
//! Everything the activation path touches that is not modelled yet fails loudly, and
//! [`Duel::effect_is_supported`] keeps unsupported effects out of a running duel.

use crate::api::{Duel, LogKind};
use crate::ids::{CardId, EffectId, GroupId};
use crate::processor::Flow;
use crate::processor::{AddChainStep, SolveChainStep, SolveContinuousStep, Unit};
use crate::script::lua::{CoroutineStep, ObjHandle, Param};
use crate::types::constants as c;
use std::collections::HashMap;

/// `PLAYER_NONE`.
pub(crate) const PLAYER_NONE: u8 = 2;

pub(crate) const CHAIN_DISABLE_ACTIVATE: u32 = 0x01;
pub(crate) const CHAIN_DISABLE_EFFECT: u32 = 0x02;
pub(crate) const CHAIN_HAND_EFFECT: u32 = 0x04;
pub(crate) const CHAIN_CONTINUOUS_CARD: u32 = 0x08;
pub(crate) const CHAIN_ACTIVATING: u32 = 0x10;
pub(crate) const CHAIN_HAND_TRIGGER: u32 = 0x20;

/// `EFFECT_FLAG_*` bits used by activation (and `EFFECT_FLAG2_*` for the second word).
pub(crate) mod eflag {
    pub const COUNT_LIMIT: u32 = 0x0004;
    pub const FUNC_VALUE: u32 = 0x0002;
    pub const CANNOT_DISABLE: u32 = 0x0400;
    pub const CONTINUOUS_TARGET: u32 = 0x800_0000;
    pub const CANNOT_INACTIVATE: u32 = 0x200_0000;
    pub const FIELD_ONLY: u32 = 0x0008;
    pub const CARD_TARGET: u32 = 0x0010;
    pub const SET_AVAILABLE: u32 = 0x0100;
    pub const BOTH_SIDE: u32 = 0x1000;
    pub const DAMAGE_STEP: u32 = 0x4000;
    pub const DAMAGE_CAL: u32 = 0x8000;
    pub const NO_TURN_RESET: u32 = 0x40_0000;
    pub const EVENT_PLAYER: u32 = 0x80_0000;
    pub const LIMIT_ZONE: u32 = 0x1000_0000;
    pub const DELAY: u32 = 0x1_0000;
    pub const SINGLE_RANGE: u32 = 0x2_0000;
    pub const FLAG2_CONTINUOUS_EQUIP: u32 = 0x0001;
    pub const FLAG2_COF: u32 = 0x0002;
    pub const FLAG2_CHECK_SIMULTANEOUS: u32 = 0x0004;
    pub const FLAG2_FORCE_ACTIVATE_LOCATION: u32 = 0x4000_0000;
}

/// Which function of an effect a coroutine unit runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FunctionKind {
    Cost,
    Target,
    Operation,
}

/// An event. Upstream: `struct tevent`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TEvent {
    pub(crate) trigger_card: Option<CardId>,
    pub(crate) event_cards: Option<GroupId>,
    pub(crate) reason_effect: Option<EffectId>,
    pub(crate) event_code: u32,
    pub(crate) event_value: u32,
    pub(crate) reason: u32,
    pub(crate) event_player: u8,
    pub(crate) reason_player: u8,
    pub(crate) global_id: u32,
}

/// What an operation info records. Upstream: `struct optarget`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OpTarget {
    pub(crate) op_cards: Option<GroupId>,
    pub(crate) op_count: u8,
    pub(crate) op_player: u8,
    pub(crate) op_param: i32,
}

/// The card state a chain link remembers. Upstream: `chain::triggering_state` (the parts
/// `Duel.GetChainInfo` can report today).
#[derive(Debug, Clone, Default)]
pub(crate) struct TriggeringState {
    pub(crate) code: u32,
    pub(crate) code2: u32,
    pub(crate) card_type: u32,
    pub(crate) level: u32,
    pub(crate) rank: u32,
    pub(crate) attribute: u32,
    pub(crate) race: u64,
    pub(crate) attack: i32,
    pub(crate) defense: i32,
    pub(crate) link: u32,
    pub(crate) lscale: u32,
    pub(crate) rscale: u32,
    pub(crate) setcodes: Vec<u16>,
}

/// An effect on (or about to be put on) the chain. Upstream: `struct chain`.
#[derive(Debug, Clone)]
pub(crate) struct Chain {
    pub(crate) evt: TEvent,
    pub(crate) chain_count: u8,
    pub(crate) triggering_player: u8,
    pub(crate) triggering_controler: u8,
    pub(crate) triggering_position: u32,
    pub(crate) target_player: u8,
    pub(crate) disable_player: u8,
    pub(crate) was_just_sent: bool,
    pub(crate) chain_id: u16,
    pub(crate) triggering_location: u16,
    pub(crate) triggering_sequence: u32,
    pub(crate) triggering_status: u32,
    /// `triggering_summon_type` (`summon.type & 0xff00ffff`), `triggering_summon_location`, `triggering_summon_proc_complete`.
    pub(crate) triggering_summon: (u32, u8, bool),
    pub(crate) replace_op: i32,
    /// `arg.backed_up_operation` of `SolveChain`: the operation a replacement displaced.
    pub(crate) backed_up_operation: i32,
    pub(crate) target_param: i32,
    pub(crate) flag: u32,
    pub(crate) event_id: u32,
    pub(crate) triggering_effect: EffectId,
    pub(crate) target_cards: Option<GroupId>,
    pub(crate) disable_reason: Option<EffectId>,
    pub(crate) applied_chain_counters: Option<Vec<u32>>,
    pub(crate) opinfos: HashMap<u64, OpTarget>,
    /// `chain::possibleopinfos` (`Duel.SetPossibleOperationInfo`).
    pub(crate) possible_opinfos: HashMap<u64, OpTarget>,
    pub(crate) state: TriggeringState,
}

impl Chain {
    /// A blank chain link for `effect`.
    pub(crate) fn new(effect: EffectId) -> Self {
        Self {
            evt: TEvent::default(),
            chain_count: 0,
            triggering_player: PLAYER_NONE,
            triggering_controler: 0,
            triggering_position: 0,
            target_player: PLAYER_NONE,
            disable_player: PLAYER_NONE,
            was_just_sent: false,
            chain_id: 0,
            triggering_location: 0,
            triggering_sequence: 0,
            triggering_status: 0,
            triggering_summon: (0, 0, false),
            replace_op: 0,
            backed_up_operation: 0,
            target_param: 0,
            flag: 0,
            event_id: 0,
            triggering_effect: effect,
            target_cards: None,
            disable_reason: None,
            applied_chain_counters: None,
            opinfos: HashMap::new(),
            possible_opinfos: HashMap::new(),
            state: TriggeringState::default(),
        }
    }
}

/// The event queues. Upstream: `core.queue_event` and friends.
#[derive(Debug, Default)]
pub(crate) struct EventQueues {
    pub(crate) queue_event: Vec<TEvent>,
    pub(crate) instant_event: Vec<TEvent>,
    pub(crate) point_event: Vec<TEvent>,
    pub(crate) delayed_activate_event: Vec<TEvent>,
    pub(crate) full_event: Vec<TEvent>,
    pub(crate) used_event: Vec<TEvent>,
    pub(crate) single_event: Vec<TEvent>,
    pub(crate) solving_event: Vec<TEvent>,
    pub(crate) sub_solving_event: Vec<TEvent>,
}

impl Duel {
    // ---- effect state helpers ----

    /// Upstream: `effect::set_activate_location`.
    pub(crate) fn effect_set_activate_location(&mut self, e: EffectId) {
        let Some(h) = self.effect_get_handler(e) else {
            return;
        };
        let (loc, seq) = (
            u32::from(self.cards[h.0 as usize].location),
            self.cards[h.0 as usize].sequence,
        );
        let d = &mut self.effects[e.0 as usize];
        d.active_location = loc;
        d.active_sequence = seq;
    }

    /// Upstream: `effect::set_active_type`.
    pub(crate) fn effect_set_active_type(&mut self, e: EffectId) {
        let Some(h) = self.effect_get_handler(e) else {
            return;
        };
        let mut t = self.card_get_type(h);
        if u64::from(t) & c::TYPE_TRAPMONSTER != 0 {
            t &= !(c::TYPE_TRAP as u32);
        }
        self.effects[e.0 as usize].active_type = t;
    }

    /// Upstream: `effect::get_active_type`.
    pub(crate) fn effect_get_active_type(&mut self, e: EffectId) -> u32 {
        let d = &self.effects[e.0 as usize];
        if d.kind & 0x7f0 != 0 {
            if d.active_type != 0 {
                return d.active_type;
            }
            let h = d.handler.expect("an activated effect has a handler");
            if u64::from(d.kind) & c::EFFECT_TYPE_ACTIVATE != 0
                && u64::from(self.cards[h.0 as usize].data.card_type) & c::TYPE_PENDULUM != 0
            {
                return (c::TYPE_PENDULUM + c::TYPE_SPELL) as u32;
            }
            self.card_get_type(h)
        } else {
            let o = d.owner.expect("an effect has an owner");
            self.card_get_type(o)
        }
    }

    /// Upstream: `effect::get_speed`.
    pub(crate) fn effect_get_speed(&mut self, e: EffectId) -> u32 {
        let (kind, handler) = (
            u64::from(self.effects[e.0 as usize].kind),
            self.effect_get_handler(e),
        );
        if kind & c::EFFECT_TYPE_ACTIONS == 0 {
            return 0;
        }
        if kind & (c::EFFECT_TYPE_TRIGGER_O | c::EFFECT_TYPE_TRIGGER_F | c::EFFECT_TYPE_IGNITION)
            != 0
        {
            1
        } else if kind & (c::EFFECT_TYPE_QUICK_O | c::EFFECT_TYPE_QUICK_F) != 0 {
            2
        } else if kind & c::EFFECT_TYPE_ACTIVATE != 0 {
            let h = handler.expect("an activate effect has a handler");
            let t = u64::from(self.cards[h.0 as usize].data.card_type);
            if t & c::TYPE_MONSTER != 0 {
                0
            } else if t & c::TYPE_SPELL != 0 {
                if t & c::TYPE_QUICKPLAY != 0
                    || self
                        .card_is_affected_by_effect(h, c::EFFECT_BECOME_QUICK as u32)
                        .is_some()
                {
                    2
                } else {
                    1
                }
            } else if t & c::TYPE_COUNTER != 0 {
                3
            } else {
                2
            }
        } else {
            0
        }
    }

    /// The key of `field::generate_count_map_key`.
    fn count_key(code: u32, flag: u8, hopt_index: u8, player: u8) -> u64 {
        u64::from(code) << 32
            | u64::from(u32::from(hopt_index) << 16 | u32::from(flag) << 8 | u32::from(player))
    }

    /// Upstream: `field::get_count_map(flag)`.
    fn count_map(&mut self, flag: u8) -> &mut HashMap<u64, u32> {
        if u64::from(flag) & c::EFFECT_COUNT_CODE_DUEL != 0 {
            &mut self.core.counts.effect_count_code_duel
        } else if u64::from(flag) & c::EFFECT_COUNT_CODE_CHAIN != 0 {
            &mut self.core.counts.effect_count_code_chain
        } else {
            &mut self.core.counts.effect_count_code
        }
    }

    /// Upstream: `field::get_effect_code`.
    fn get_effect_code(&mut self, code: u32, flag: u8, hopt_index: u8, player: u8) -> u32 {
        self.count_map(flag)
            .get(&Self::count_key(code, flag, hopt_index, player))
            .copied()
            .unwrap_or(0)
    }

    /// Upstream: `field::add_effect_code`.
    fn add_effect_code(&mut self, code: u32, flag: u8, hopt_index: u8, player: u8) {
        *self
            .count_map(flag)
            .entry(Self::count_key(code, flag, hopt_index, player))
            .or_insert(0) += 1;
    }

    /// Upstream: `field::remove_oath_effect`: removes the oath effects `reason` registered.
    pub(crate) fn remove_oath_effect(&mut self, reason: EffectId) {
        let doomed: Vec<EffectId> = self
            .field
            .effects
            .oath
            .iter()
            .filter(|&&(_, r)| r == Some(reason))
            .map(|&(e, _)| e)
            .collect();
        for e in doomed {
            self.field.effects.oath.retain(|&(o, _)| o != e);
            if self.effects[e.0 as usize].flag[0] & eflag::FIELD_ONLY != 0 {
                self.field_remove_global_effect(e);
            } else if let Some(h) = self.effect_get_handler(e) {
                self.card_remove_effect(h, e)
                    .expect("a registered oath effect can be removed");
            }
        }
    }

    /// Upstream: `field::release_oath_relation`.
    pub(crate) fn release_oath_relation(&mut self, reason: EffectId) {
        for (_, r) in self.field.effects.oath.iter_mut() {
            if *r == Some(reason) {
                *r = None;
            }
        }
    }

    /// Upstream: `field::negate_chain`.
    pub(crate) fn negate_chain(&mut self, chaincount: u8) -> bool {
        let Some(count) = self.resolve_chain_index(chaincount) else {
            return false;
        };
        let ch = self.core.chains.current_chain[count - 1].clone();
        let e = ch.triggering_effect;
        let handler = self
            .effect_get_handler(e)
            .expect("a chained effect has a handler");
        if ch.flag & CHAIN_DISABLE_ACTIVATE != 0
            || !self.is_chain_negatable(ch.chain_count)
            || !self.card_is_affected_by(handler, self.core.reason_effect)
        {
            return false;
        }
        let (reason, player) = (self.core.reason_effect, self.core.reason_player);
        {
            let link = &mut self.core.chains.current_chain[count - 1];
            link.flag |= CHAIN_DISABLE_ACTIVATE;
            link.disable_reason = reason;
            link.disable_player = player;
        }
        let related = self.cards[handler.0 as usize]
            .relate_effect
            .contains(&(e, ch.chain_id));
        if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0
            && related
            && u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_SZONE
        {
            self.cards[handler.0 as usize].status |=
                (c::STATUS_LEAVE_CONFIRMED | c::STATUS_ACTIVATE_DISABLED) as u32;
        }
        emit!(self, |w| {
            w.u8(c::MSG_CHAIN_NEGATED as u8)
                .u8(u8::try_from(count).expect("small"));
        });
        self.release_hidden_chain_relation(&ch, handler);
        true
    }

    /// Upstream: `field::disable_chain`.
    pub(crate) fn disable_chain(&mut self, chaincount: u8) -> bool {
        let Some(count) = self.resolve_chain_index(chaincount) else {
            return false;
        };
        let ch = self.core.chains.current_chain[count - 1].clone();
        let handler = self
            .effect_get_handler(ch.triggering_effect)
            .expect("a chained effect has a handler");
        if ch.flag & CHAIN_DISABLE_EFFECT != 0
            || !self.is_chain_disablable(ch.chain_count)
            || !self.card_is_affected_by(handler, self.core.reason_effect)
        {
            return false;
        }
        let (reason, player) = (self.core.reason_effect, self.core.reason_player);
        {
            let link = &mut self.core.chains.current_chain[count - 1];
            link.flag |= CHAIN_DISABLE_EFFECT;
            link.disable_reason = reason;
            link.disable_player = player;
        }
        emit!(self, |w| {
            w.u8(c::MSG_CHAIN_DISABLED as u8)
                .u8(u8::try_from(count).expect("small"));
        });
        self.release_hidden_chain_relation(&ch, handler);
        true
    }

    /// The 1-based index the chain natives address: out of range means the last link; `None` on an empty chain.
    fn resolve_chain_index(&self, chaincount: u8) -> Option<usize> {
        let len = self.core.chains.current_chain.len();
        if len == 0 {
            return None;
        }
        Some(if usize::from(chaincount) > len || chaincount < 1 {
            len
        } else {
            usize::from(chaincount)
        })
    }

    /// The tail shared by `negate_chain` and `disable_chain`: a link activated from the Deck or face-down in the
    /// Extra Deck loses its relation to the card unless `DUEL_RETURN_TO_DECK_TRIGGERS` is set.
    fn release_hidden_chain_relation(&mut self, ch: &Chain, handler: CardId) {
        let facedown_extra = u64::from(ch.triggering_location) == c::LOCATION_EXTRA
            && u64::from(ch.triggering_position) & c::POS_FACEDOWN != 0;
        if !self.field.is_flag(c::DUEL_RETURN_TO_DECK_TRIGGERS)
            && (u64::from(ch.triggering_location) == c::LOCATION_DECK || facedown_extra)
        {
            self.cards[handler.0 as usize]
                .relate_effect
                .remove(&(ch.triggering_effect, ch.chain_id));
        }
    }

    /// Upstream: `field::is_chain_negatable`.
    pub(crate) fn is_chain_negatable(&mut self, chaincount: u8) -> bool {
        if usize::from(chaincount) > self.core.chains.current_chain.len() {
            return false;
        }
        let e = if chaincount == 0 {
            self.core.chains.current_chain.last()
        } else {
            self.core
                .chains
                .current_chain
                .get(usize::from(chaincount) - 1)
        };
        let Some(e) = e.map(|ch| ch.triggering_effect) else {
            return false;
        };
        if self.effects[e.0 as usize].flag[0] & eflag::CANNOT_INACTIVATE != 0 {
            return false;
        }
        self.field_effect_blocks_chain(c::EFFECT_CANNOT_INACTIVATE as u32, chaincount)
    }

    /// True when no available global effect with `code` has a value function that returns truthy for
    /// `chaincount` (upstream: the `filter_field_effect` + `check_value_condition(1)` loop).
    fn field_effect_blocks_chain(&mut self, code: u32, chaincount: u8) -> bool {
        let mut effs: Vec<EffectId> = self
            .field
            .effects
            .aura
            .range(code)
            .into_iter()
            .filter(|&e| self.effect_is_available(e))
            .collect();
        effs.sort_by_key(|e| self.effects[e.0 as usize].id);
        for e in effs {
            if self.effect_check_value_condition(
                e,
                &[crate::effects::CArg::Int(i64::from(chaincount))],
            ) {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::is_chain_disablable`.
    pub(crate) fn is_chain_disablable(&mut self, chaincount: u8) -> bool {
        if usize::from(chaincount) > self.core.chains.current_chain.len() {
            return false;
        }
        let e = if chaincount == 0 {
            self.core.chains.current_chain.last()
        } else {
            self.core
                .chains
                .current_chain
                .get(usize::from(chaincount) - 1)
        };
        let Some(e) = e.map(|ch| ch.triggering_effect) else {
            return false;
        };
        let handler = self
            .effect_get_handler(e)
            .expect("a chained effect has a handler");
        if self.cards[handler.0 as usize].status & c::STATUS_FORBIDDEN as u32 == 0 {
            if self.effects[e.0 as usize].flag[0] & eflag::CANNOT_DISABLE != 0 {
                return false;
            }
            if !self.field_effect_blocks_chain(c::EFFECT_CANNOT_DISEFFECT as u32, chaincount) {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::is_chain_disabled`.
    pub(crate) fn is_chain_disabled(&mut self, chaincount: u8) -> bool {
        if usize::from(chaincount) > self.core.chains.current_chain.len() {
            return false;
        }
        let ch = if chaincount == 0 {
            self.core.chains.current_chain.last()
        } else {
            self.core
                .chains
                .current_chain
                .get(usize::from(chaincount) - 1)
        };
        let Some(ch) = ch.cloned() else { return false };
        if ch.flag & CHAIN_DISABLE_EFFECT != 0 {
            return true;
        }
        let handler = self
            .effect_get_handler(ch.triggering_effect)
            .expect("a chained effect has a handler");
        let marks: Vec<EffectId> = self.cards[handler.0 as usize]
            .effects
            .single
            .range(c::EFFECT_DISABLE_CHAIN as u32);
        for m in marks {
            if self.effects[m.0 as usize].value == i32::from(ch.chain_id) {
                self.effects[m.0 as usize].reset_flag |= 0x8000_0000;
                return true;
            }
        }
        false
    }

    /// Upstream: `field::check_card_counter(card, ..)`: a custom counter of `activity` that is still 0
    /// for `player` becomes 1 once its filter refuses the card.
    pub(crate) fn check_card_counter(&mut self, card: CardId, activity: u8, player: u8) {
        self.check_card_counter_group(&[card], activity, player);
    }

    /// Upstream: `field::check_card_counter(group, ..)`: one refused card is enough.
    pub(crate) fn check_card_counter_group(&mut self, cards: &[CardId], activity: u8, player: u8) {
        let Some(slot) = crate::processor::counter_index(activity) else {
            return;
        };
        for i in 0..self.core.counts.custom_counters[slot].len() {
            let (function, amount) = {
                let v = &self.core.counts.custom_counters[slot][i].1;
                (v.function, v.amount[usize::from(player)])
            };
            if amount != 0 {
                continue;
            }
            for &card in cards {
                if !self.check_condition_args(function, &[crate::effects::CArg::Card(card)]) {
                    self.core.counts.custom_counters[slot][i].1.amount[usize::from(player)] += 1;
                    break;
                }
            }
        }
    }

    /// Upstream: `field::check_chain_counter`: the ids of the chain counters this activation raised.
    pub(crate) fn check_chain_counter(
        &mut self,
        effect: EffectId,
        player: u8,
        chain_count: u8,
    ) -> Option<Vec<u32>> {
        let slot = crate::processor::counter_index(7).expect("the chain slot exists");
        let mut raised: Option<Vec<u32>> = None;
        for i in 0..self.core.counts.custom_counters[slot].len() {
            let (id, function) = (
                self.core.counts.custom_counters[slot][i].0,
                self.core.counts.custom_counters[slot][i].1.function,
            );
            let args = [
                crate::effects::CArg::Effect(Some(effect)),
                crate::effects::CArg::Int(i64::from(player)),
                crate::effects::CArg::Int(i64::from(chain_count)),
            ];
            if !self.check_condition_args(function, &args) {
                self.core.counts.custom_counters[slot][i].1.amount[usize::from(player)] += 1;
                raised.get_or_insert_with(Vec::new).push(id);
            }
        }
        raised
    }

    /// Upstream: `field::restore_chain_counter`.
    pub(crate) fn restore_chain_counter(&mut self, player: u8, counters: &[u32]) {
        let slot = crate::processor::counter_index(7).expect("the chain slot exists");
        for id in counters {
            if let Some((_, v)) = self.core.counts.custom_counters[slot]
                .iter_mut()
                .find(|(i, _)| i == id)
            {
                v.amount[usize::from(player)] = v.amount[usize::from(player)].wrapping_sub(1);
            }
        }
    }

    /// The `for(ch_lim : core.chains.chain_limit) release_function_handle; core.chains.chain_limit.clear()` of upstream.
    pub(crate) fn clear_chain_limit(&mut self) {
        let limits = std::mem::take(&mut self.core.chains.chain_limit);
        self.release_chain_limits(&limits);
    }

    pub(crate) fn release_chain_limits(&mut self, limits: &[crate::processor::ChainLimit]) {
        if !limits.is_empty() {
            self.with_lua(|lua| limits.iter().for_each(|l| lua.release_function(l.function)));
        }
    }

    /// Upstream: `field::change_chain_effect`: replace the operation of a chain link (the last one
    /// when `chaincount` is out of range).
    pub(crate) fn change_chain_effect(&mut self, chaincount: u8, replacement: i32) {
        let len = self.core.chains.current_chain.len();
        if len == 0 {
            return;
        }
        let idx = if chaincount == 0 || usize::from(chaincount) > len {
            len - 1
        } else {
            usize::from(chaincount) - 1
        };
        self.core.chains.current_chain[idx].replace_op = replacement;
        let e = self.core.chains.current_chain[idx].triggering_effect;
        let handler = self
            .effect_get_handler(e)
            .expect("a chained effect has a handler");
        if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0
            && u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_SZONE
        {
            self.cards[handler.0 as usize].status |= c::STATUS_LEAVE_CONFIRMED as u32;
        }
    }

    /// `Duel.NegateRelatedChain`: mark every link of `card` still related to it as disabled.
    pub(crate) fn negate_related_chain(
        &mut self,
        card: CardId,
        reset_flag: u32,
    ) -> Result<(), String> {
        if self.core.chains.current_chain.len() < 2
            || !self.card_is_affected_by(card, self.core.reason_effect)
        {
            return Ok(());
        }
        let links: Vec<(EffectId, u16)> = self
            .core
            .chains
            .current_chain
            .iter()
            .rev()
            .map(|ch| (ch.triggering_effect, ch.chain_id))
            .collect();
        for (e, chain_id) in links {
            if self.effect_get_handler(e) == Some(card)
                && self.cards[card.0 as usize]
                    .relate_effect
                    .contains(&(e, chain_id))
            {
                let owner = self
                    .core
                    .reason_effect
                    .and_then(|r| self.effect_get_handler(r));
                let neg =
                    EffectId(u32::try_from(self.effects.len()).expect("effect count fits u32"));
                let mut data =
                    crate::script::effect::EffectData::new(owner, self.core.reason_player);
                data.kind = c::EFFECT_TYPE_SINGLE as u16;
                data.code = c::EFFECT_DISABLE_CHAIN as u32;
                data.value = i32::from(chain_id);
                data.reset_flag = (c::RESET_CHAIN | c::RESET_EVENT) as u32 | reset_flag;
                self.effects.push(data);
                self.register_pushed_effect();
                self.card_add_effect(card, neg)?;
            }
        }
        Ok(())
    }

    /// The `EFFECT_DISABLE_CHAIN` mark `EFFECT_DISABLE_EFFECT` puts on a handler whose effect is being put on the
    /// chain (`process_single_event`'s queue and `AddChain` step 2): owned by the disabling effect's owner, valued with the
    /// chain id, reset with the disabling effect's value (and at the end of the chain when `reset_chain`).
    fn add_disable_chain_mark(
        &mut self,
        handler: CardId,
        deffect: EffectId,
        chain_id: u16,
        reset_chain: bool,
    ) {
        let owner = self.effects[deffect.0 as usize].owner;
        let value = self.effect_get_value(deffect, None, &[]);
        let neg = EffectId(u32::try_from(self.effects.len()).expect("effect count fits u32"));
        let mut data = crate::script::effect::EffectData::new(owner, PLAYER_NONE);
        data.kind = c::EFFECT_TYPE_SINGLE as u16;
        data.code = c::EFFECT_DISABLE_CHAIN as u32;
        data.value = i32::from(chain_id);
        data.reset_flag = (if reset_chain {
            c::RESET_CHAIN as u32
        } else {
            0
        }) | c::RESET_EVENT as u32
            | value as u32;
        self.effects.push(data);
        self.register_pushed_effect();
        self.card_add_effect(handler, neg)
            .expect("a disable-chain mark can be registered");
    }

    /// The tail of the negated-summon cleanup (`DUEL_CANNOT_SUMMON_OATH_OLD` off): a count-limited procedure effect with
    /// `EFFECT_COUNT_CODE_OATH` takes its count back (`dec_effect_code(count_code, count_flag, count_hopt_index, sumplayer)`).
    pub(crate) fn dec_oath_procedure_count(&mut self, proc: EffectId, sumplayer: u8) {
        let d = &self.effects[proc.0 as usize];
        if d.flag[0] & eflag::COUNT_LIMIT != 0
            && u64::from(d.count_flag) & c::EFFECT_COUNT_CODE_OATH != 0
        {
            let (code, flag, hopt) = (d.count_code, d.count_flag, d.count_hopt_index);
            self.dec_effect_code(code, flag, hopt, sumplayer);
        }
    }

    /// Upstream: `field::dec_effect_code`.
    pub(crate) fn dec_effect_code(&mut self, code: u32, flag: u8, hopt_index: u8, player: u8) {
        if let Some(n) = self
            .count_map(flag)
            .get_mut(&Self::count_key(code, flag, hopt_index, player))
        {
            *n = n.saturating_sub(1);
        }
    }

    /// The code and player a count-code effect is counted under: its handler's field id for
    /// `EFFECT_COUNT_CODE_SINGLE`, else its own code and the activating player.
    fn count_subject(&self, e: EffectId, player: u8) -> (u32, u8) {
        let d = &self.effects[e.0 as usize];
        if u64::from(d.count_flag) & c::EFFECT_COUNT_CODE_SINGLE != 0 {
            let handler = d.handler.expect("a count-limited effect has a handler");
            (self.cards[handler.0 as usize].fieldid, PLAYER_NONE)
        } else {
            (d.count_code, player)
        }
    }

    /// Upstream: `effect::check_count_limit`.
    pub(crate) fn effect_check_count_limit(&mut self, e: EffectId, player: u8) -> bool {
        let d = &self.effects[e.0 as usize];
        if d.flag[0] & eflag::COUNT_LIMIT == 0 {
            return true;
        }
        if d.count_limit == 0 {
            return false;
        }
        if d.count_code != 0 || d.count_flag != 0 {
            let (max, flag, hopt) = (
                u32::from(d.count_limit_max),
                d.count_flag,
                d.count_hopt_index,
            );
            let (code, who) = self.count_subject(e, player);
            if self.get_effect_code(code, flag, hopt, who) >= max {
                return false;
            }
        }
        true
    }

    /// Upstream: `effect::dec_count`.
    pub(crate) fn effect_dec_count(&mut self, e: EffectId, player: u8) {
        let d = &mut self.effects[e.0 as usize];
        if d.flag[0] & eflag::COUNT_LIMIT == 0 || d.count_limit == 0 {
            return;
        }
        if (d.count_code == 0 && d.count_flag == 0) || d.flag[0] & eflag::NO_TURN_RESET != 0 {
            d.count_limit -= 1;
        }
        let (counted, flag, hopt) = (
            d.count_code != 0 || d.count_flag != 0,
            d.count_flag,
            d.count_hopt_index,
        );
        if counted {
            let (code, who) = self.count_subject(e, player);
            self.add_effect_code(code, flag, hopt, who);
        }
    }

    /// Upstream: `effect::inc_count`.
    pub(crate) fn effect_inc_count(&mut self, e: EffectId, player: u8) {
        let d = &mut self.effects[e.0 as usize];
        if d.flag[0] & eflag::COUNT_LIMIT == 0 || d.count_limit == 0 {
            return;
        }
        if ((d.count_code == 0 && d.count_flag == 0) || d.flag[0] & eflag::NO_TURN_RESET != 0)
            && d.count_limit != d.count_limit_max
        {
            d.count_limit += 1;
        }
        let (counted, flag, hopt) = (
            d.count_code != 0 || d.count_flag != 0,
            d.count_flag,
            d.count_hopt_index,
        );
        if counted {
            let (code, who) = self.count_subject(e, player);
            self.dec_effect_code(code, flag, hopt, who);
        }
    }

    /// Upstream: `chain::set_triggering_state`, for the part later code reads (the cached
    /// code/type/stat snapshot used by `Duel.GetChainInfo` is not kept yet).
    pub(crate) fn chain_set_triggering_state(&mut self, ch: &mut Chain, card: CardId) {
        ch.state = TriggeringState {
            code: self.card_get_code(card),
            code2: self.card_get_another_code(card),
            card_type: self.card_get_type(card),
            level: self.card_get_level(card),
            rank: self.card_get_rank(card),
            attribute: self.card_get_attribute(card),
            race: self.card_get_race(card),
            attack: self.card_get_attack(card),
            defense: self.card_get_defense(card),
            link: self.card_get_link(card),
            lscale: self.card_get_scale(card, true),
            rscale: self.card_get_scale(card, false),
            setcodes: {
                let mut s = self.card_get_set_card(card);
                s.sort_unstable();
                s.dedup();
                s
            },
        };
        let k = &self.cards[card.0 as usize];
        ch.triggering_controler = k.controller.map_or(PLAYER_NONE, |p| p.id());
        ch.triggering_location = u16::from(k.location);
        let loc = u64::from(k.location);
        if loc & (c::LOCATION_MZONE | c::LOCATION_SZONE) != 0 {
            let seq = k.sequence;
            let mzone = loc == c::LOCATION_MZONE;
            let extra = if !mzone && seq == 5 {
                c::LOCATION_FZONE
            } else if !mzone && k.pzone {
                c::LOCATION_PZONE
            } else if !mzone {
                c::LOCATION_STZONE
            } else if seq >= 5 {
                c::LOCATION_EMZONE
            } else {
                c::LOCATION_MMZONE
            };
            ch.triggering_location |= extra as u16;
        }
        ch.triggering_sequence = k.sequence;
        ch.triggering_position = k.position;
        ch.triggering_status = k.status;
        ch.triggering_summon = (
            k.summon_type & 0xff00_ffff,
            k.summon_location,
            k.status & c::STATUS_PROC_COMPLETE as u32 != 0,
        );
    }

    // ---- Lua calls ----

    fn handle_of_effect(&self, e: Option<EffectId>) -> ObjHandle {
        e.map(|e| self.effects[e.0 as usize].lua.clone())
            .unwrap_or_default()
    }

    pub(crate) fn handle_of_group(&self, g: Option<GroupId>) -> ObjHandle {
        g.and_then(|g| self.groups.get(g.0 as usize))
            .map(|g| g.lua.clone())
            .unwrap_or_default()
    }

    /// `interpreter::check_condition(function, n)` for the usual event parameter list:
    /// `(effect, player, event_cards, event_player, event_value, reason_effect, reason,
    /// reason_player[, chk])`.
    pub(crate) fn check_event_function(
        &mut self,
        function: i32,
        effect: EffectId,
        player: u8,
        evt: &TEvent,
        chk: Option<i64>,
    ) -> bool {
        let (eh, gh, rh) = (
            self.handle_of_effect(Some(effect)),
            self.handle_of_group(evt.event_cards),
            self.handle_of_effect(evt.reason_effect),
        );
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let mut params = vec![
                Param::Object(&eh),
                Param::Int(i64::from(player)),
                Param::Object(&gh),
                Param::Int(i64::from(evt.event_player)),
                Param::Int(i64::from(evt.event_value)),
                Param::Object(&rh),
                Param::Int(i64::from(evt.reason)),
                Param::Int(i64::from(evt.reason_player)),
            ];
            if let Some(v) = chk {
                params.push(Param::Int(v));
            }
            lua.call_condition(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(LogKind::Error, &m);
        }
        result
    }

    /// Upstream: `effect::get_value(7)` called with `(player, eg, ep, ev, re, r, rp)` for an `EFFECT_FLAG_LIMIT_ZONE` effect:
    /// the zones (a bit mask) the activated card may go to.
    pub(crate) fn effect_limit_zone(&mut self, e: EffectId, player: u8, evt: &TEvent) -> u32 {
        if self.effects[e.0 as usize].flag[0] & 0x0002 == 0 {
            return self.effects[e.0 as usize].value as u32;
        }
        let function = self.effects[e.0 as usize].value;
        let (eh, gh, rh) = (
            self.handle_of_effect(Some(e)),
            self.handle_of_group(evt.event_cards),
            self.handle_of_effect(evt.reason_effect),
        );
        let mut errors = Vec::new();
        let out = self.with_lua(|lua| {
            let params = vec![
                Param::Object(&eh),
                Param::Int(i64::from(player)),
                Param::Object(&gh),
                Param::Int(i64::from(evt.event_player)),
                Param::Int(i64::from(evt.event_value)),
                Param::Object(&rh),
                Param::Int(i64::from(evt.reason)),
                Param::Int(i64::from(evt.reason_player)),
            ];
            lua.call_value_function(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(LogKind::Error, &m);
        }
        out.and_then(|v| v.first().copied()).unwrap_or(0) as u32
    }

    /// Upstream: `field::check_chain_target`.
    pub(crate) fn check_chain_target(&mut self, chaincount: u8, card: CardId) -> bool {
        let n = self.core.chains.current_chain.len();
        if usize::from(chaincount) > n {
            return false;
        }
        let idx = if chaincount == 0 {
            n - 1
        } else {
            usize::from(chaincount) - 1
        };
        let (effect, tp, evt) = {
            let ch = &self.core.chains.current_chain[idx];
            (ch.triggering_effect, ch.triggering_player, ch.evt.clone())
        };
        let (flag, target) = (
            self.effects[effect.0 as usize].flag[0],
            self.effects[effect.0 as usize].target,
        );
        if flag & eflag::CARD_TARGET == 0 || target == 0 {
            return false;
        }
        let (eh, gh, rh) = (
            self.handle_of_effect(Some(effect)),
            self.handle_of_group(evt.event_cards),
            self.handle_of_effect(evt.reason_effect),
        );
        let ch_card = self.cards[card.0 as usize].lua.clone();
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let params = vec![
                Param::Object(&eh),
                Param::Int(i64::from(tp)),
                Param::Object(&gh),
                Param::Int(i64::from(evt.event_player)),
                Param::Int(i64::from(evt.event_value)),
                Param::Object(&rh),
                Param::Int(i64::from(evt.reason)),
                Param::Int(i64::from(evt.reason_player)),
                Param::Int(0),
                Param::Object(&ch_card),
            ];
            lua.call_condition(target, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(LogKind::Error, &m);
        }
        result
    }

    /// Upstream: `field::change_target`.
    pub(crate) fn change_target_cards(&mut self, chaincount: u8, targets: Vec<CardId>) {
        let n = self.core.chains.current_chain.len();
        if n == 0 {
            return;
        }
        let idx = if usize::from(chaincount) > n || chaincount < 1 {
            n - 1
        } else {
            usize::from(chaincount) - 1
        };
        let Some(group) = self.core.chains.current_chain[idx].target_cards else {
            return;
        };
        let (e, id) = (
            self.core.chains.current_chain[idx].triggering_effect,
            self.core.chains.current_chain[idx].chain_id,
        );
        for old in self.groups[group.0 as usize].container.clone() {
            self.cards[old.0 as usize].relate_effect.remove(&(e, id));
        }
        self.groups[group.0 as usize].container = targets;
        let container = self.groups[group.0 as usize].container.clone();
        for &card in &container {
            self.cards[card.0 as usize].relate_effect.insert((e, id));
        }
        if self.effects[e.0 as usize].flag[0] & eflag::CARD_TARGET != 0 {
            let cards = &self.cards;
            emit!(self, |w| {
                w.u8(c::MSG_BECOME_TARGET as u8).u32(container.len() as u32);
                for &card in &container {
                    cards[card.0 as usize].write_info_location(w);
                }
            });
        }
    }

    /// Upstream: `field::change_target_player`.
    pub(crate) fn change_target_player(&mut self, chaincount: u8, playerid: u8) {
        if let Some(i) = self.chain_index(u32::from(chaincount)) {
            self.chain_at_mut(i).target_player = playerid;
        }
    }

    /// Upstream: `field::change_target_param`.
    pub(crate) fn change_target_param(&mut self, chaincount: u8, param: i32) {
        if let Some(i) = self.chain_index(u32::from(chaincount)) {
            self.chain_at_mut(i).target_param = param;
        }
    }

    // ---- activation checks ----

    /// Upstream: `effect::is_action_check`: `EFFECT_CANNOT_ACTIVATE` and `EFFECT_ACTIVATE_COST`.
    fn effect_is_action_check(&mut self, e: EffectId, player: u8) -> bool {
        for peff in self.filter_player_effect(player, c::EFFECT_CANNOT_ACTIVATE) {
            if self.effect_check_value_condition(
                peff,
                &[
                    crate::effects::CArg::Effect(Some(e)),
                    crate::effects::CArg::Int(i64::from(player)),
                ],
            ) {
                return false;
            }
        }
        for peff in self.filter_player_effect(player, c::EFFECT_ACTIVATE_COST) {
            let (target, cost) = {
                let d = &self.effects[peff.0 as usize];
                (d.target, d.cost)
            };
            let args = [
                crate::effects::CArg::Effect(Some(peff)),
                crate::effects::CArg::Effect(Some(e)),
                crate::effects::CArg::Int(i64::from(player)),
            ];
            if !self.check_condition_args(target, &args) {
                continue;
            }
            if !self.check_condition_args(cost, &args) {
                return false;
            }
        }
        true
    }

    /// Upstream: `effect::is_activate_ready`: condition, cost (`chk = 0`) and target (`chk = 0`).
    pub(crate) fn effect_is_activate_ready(
        &mut self,
        e: EffectId,
        player: u8,
        evt: &TEvent,
        neglect_cond: bool,
        neglect_cost: bool,
        neglect_target: bool,
    ) -> bool {
        self.effect_is_activate_ready_as(
            e,
            e,
            player,
            evt,
            neglect_cond,
            neglect_cost,
            neglect_target,
        )
    }

    /// Upstream: `effect::is_activate_ready(reason_effect, ..)`: the condition, cost and target of `e` run with `as_effect`
    /// as their `e` argument (its handler is the card of the symbolic-zone range check against the range of `e`). `check_event_c` passes `core.reason_effect`.
    pub(crate) fn effect_is_activate_ready_as(
        &mut self,
        e: EffectId,
        as_effect: EffectId,
        player: u8,
        evt: &TEvent,
        neglect_cond: bool,
        neglect_cost: bool,
        neglect_target: bool,
    ) -> bool {
        let handler = self
            .effect_get_handler(as_effect)
            .expect("an activated effect has a handler");
        if !self.effect_in_symbolic_mzone_range(e, handler) {
            return false;
        }
        let (condition, cost, target, kind) = {
            let d = &self.effects[e.0 as usize];
            (d.condition, d.cost, d.target, u64::from(d.kind))
        };
        if !neglect_cond
            && condition != 0
            && !self.check_event_function(condition, as_effect, player, evt, None)
        {
            return false;
        }
        if !neglect_cost
            && cost != 0
            && kind & c::EFFECT_TYPE_CONTINUOUS == 0
            && !self.check_event_function(cost, as_effect, player, evt, Some(0))
        {
            return false;
        }
        if !neglect_target
            && target != 0
            && !self.check_event_function(target, as_effect, player, evt, Some(0))
        {
            return false;
        }
        true
    }

    /// Upstream: `field::check_event_c`. `copy_info` stores the matching event in the top chain link.
    pub(crate) fn check_event_c(
        &mut self,
        e: EffectId,
        player: u8,
        neglect_con: bool,
        neglect_cost: bool,
        copy_info: bool,
    ) -> Option<TEvent> {
        // upstream passes `core.reason_effect` as the effect the functions see (not `peffect`)
        let as_effect = self.core.reason_effect.unwrap_or(e);
        let code = self.effects[e.0 as usize].code;
        if u64::from(code) == c::EVENT_FREE_CHAIN {
            let nil = self.core.triggers.nil_event.clone();
            let ready = self.effect_is_activate_ready_as(
                e,
                as_effect,
                player,
                &nil,
                neglect_con,
                neglect_cost,
                false,
            );
            // the caller tells a free-chain activation from an event one by the code
            return ready.then(|| TEvent {
                event_code: code,
                ..nil
            });
        }
        let candidates: Vec<TEvent> = self
            .events
            .point_event
            .iter()
            .chain(self.events.instant_event.iter())
            .filter(|ev| ev.event_code == code)
            .cloned()
            .collect();
        for ev in candidates {
            if self.effect_is_activate_ready_as(
                e,
                as_effect,
                player,
                &ev,
                neglect_con,
                neglect_cost,
                false,
            ) {
                if copy_info {
                    if let Some(last) = self.core.chains.current_chain.last_mut() {
                        last.evt = ev.clone();
                    }
                }
                return Some(ev);
            }
        }
        None
    }

    /// The continuous effects of `code` that are activateable for `evt` by their handler's controller, in container order
    /// (upstream: the `equal_range` loops of `RemoveOverlay` / `PayLPCost` over `effects.continuous_effect`).
    pub(crate) fn activateable_replace_effects(
        &mut self,
        code: u32,
        evt: &TEvent,
    ) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.field.effects.continuous.range(code) {
            let player = self.effect_handler_player(e);
            if self.effect_is_activateable(e, player, evt, [false; 5]) {
                out.push(e);
            }
        }
        out
    }

    /// Upstream: `field::effect_replace_check`: stops at the first activateable effect.
    pub(crate) fn effect_replace_check(&mut self, code: u32, evt: &TEvent) -> bool {
        for e in self.field.effects.continuous.range(code) {
            let player = self.effect_handler_player(e);
            if self.effect_is_activateable(e, player, evt, [false; 5]) {
                return true;
            }
        }
        false
    }

    /// The `EFFECT_RCOUNTER_REPLACE + countertype` loop of `field::is_player_can_remove_counter`.
    pub(crate) fn rcounter_replace_check(
        &mut self,
        player: u8,
        kind: u16,
        count: u16,
        reason: u32,
    ) -> bool {
        let evt = TEvent {
            event_cards: None,
            event_player: player,
            event_value: u32::from(count),
            reason,
            reason_effect: self.core.reason_effect,
            reason_player: player,
            ..Default::default()
        };
        self.effect_replace_check(c::EFFECT_RCOUNTER_REPLACE as u32 + u32::from(kind), &evt)
    }

    /// Upstream: `effect::is_activateable`, for the effect kinds [`Duel::effect_is_supported`]
    /// admits (no `EFFECT_TYPE_ACTIVATE` branch, no unique/chain-limit checks).
    pub(crate) fn effect_is_activateable(
        &mut self,
        e: EffectId,
        player: u8,
        evt: &TEvent,
        neglect: [bool; 5],
    ) -> bool {
        let [neglect_cond, neglect_cost, neglect_target, neglect_loc, neglect_faceup] = neglect;
        let (kind, flags, flag2, range, code) = {
            let d = &self.effects[e.0 as usize];
            (u64::from(d.kind), d.flag[0], d.flag[1], d.range, d.code)
        };
        if kind & c::EFFECT_TYPE_ACTIONS == 0 || !self.effect_check_count_limit(e, player) {
            return false;
        }
        if flags & eflag::FIELD_ONLY != 0 {
            if self.effect_get_owner_player(e) != player && flags & eflag::BOTH_SIDE == 0 {
                return false;
            }
        } else if kind & c::EFFECT_TYPE_ACTIVATE != 0 {
            let handler = self
                .effect_get_handler(e)
                .expect("an activated effect has a handler");
            if !self.activate_card_checks(e, handler, player, neglect_loc, evt) {
                return false;
            }
        } else if kind & c::EFFECT_TYPE_CONTINUOUS != 0 {
            let handler = self
                .effect_get_handler(e)
                .expect("a card effect has a handler");
            let k = &self.cards[handler.0 as usize];
            let (status, onfield, faceup) = (
                u64::from(k.status),
                u64::from(k.location) & c::LOCATION_ONFIELD != 0,
                k.position & c::POS_FACEUP as u32 != 0,
            );
            let single_range = flags & eflag::SINGLE_RANGE != 0;
            if kind & c::EFFECT_TYPE_FIELD != 0 && status & c::STATUS_BATTLE_DESTROYED != 0 {
                return false;
            }
            if (kind & c::EFFECT_TYPE_FIELD != 0
                || (kind & c::EFFECT_TYPE_SINGLE != 0 && single_range))
                && onfield
                && (!faceup || status & c::STATUS_EFFECT_ENABLED == 0)
            {
                return false;
            }
            if kind & c::EFFECT_TYPE_SINGLE != 0
                && single_range
                && !crate::effects::in_range(
                    &self.effects[e.0 as usize],
                    &self.cards[handler.0 as usize],
                    false,
                )
            {
                return false;
            }
            let owner = self.effects[e.0 as usize].owner.unwrap_or(handler);
            let forbidden_ok = self.effect_can_be_forbidden(e);
            let cannot_disable = flags & 0x0400 != 0;
            let owner_relate = flags & 0x0100_0000 != 0;
            let (ost, hst) = (u64::from(self.cards[owner.0 as usize].status), status);
            if owner_relate && forbidden_ok && ost & c::STATUS_FORBIDDEN != 0 {
                return false;
            }
            if handler == owner && forbidden_ok && hst & c::STATUS_FORBIDDEN != 0 {
                return false;
            }
            if owner_relate && !cannot_disable && ost & c::STATUS_DISABLED != 0 {
                return false;
            }
            if handler == owner && !cannot_disable && hst & c::STATUS_DISABLED != 0 {
                return false;
            }
        } else {
            let handler = self
                .effect_get_handler(e)
                .expect("an activated effect has a handler");
            let ptype = self.card_get_type(handler);
            let aty = self.effect_get_active_type(e);
            if !self.field.is_flag(c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE)
                && u64::from(ptype) & c::TYPE_MONSTER == 0
                && u64::from(aty) & c::TYPE_MONSTER != 0
            {
                return false;
            }
            if flag2 & eflag::FLAG2_CONTINUOUS_EQUIP == 0
                && u64::from(ptype) & c::TYPE_CONTINUOUS != 0
                && u64::from(ptype) & c::TYPE_EQUIP != 0
            {
                return false;
            }
            let k = &self.cards[handler.0 as usize];
            if !neglect_faceup
                && u64::from(k.location) & (c::LOCATION_ONFIELD | c::LOCATION_REMOVED) != 0
            {
                let faceup = k.position & c::POS_FACEUP as u32 != 0;
                if !faceup && flags & eflag::SET_AVAILABLE == 0 {
                    return false;
                }
                if faceup && k.status & c::STATUS_EFFECT_ENABLED as u32 == 0 {
                    return false;
                }
            }
            let phase = u64::from(self.infos.phase);
            if kind & (c::EFFECT_TYPE_FLIP | c::EFFECT_TYPE_TRIGGER_F) == 0
                && !(kind & c::EFFECT_TYPE_TRIGGER_O != 0 && kind & c::EFFECT_TYPE_SINGLE != 0)
            {
                if !(1132..=1149).contains(&code)
                    && phase == c::PHASE_DAMAGE
                    && flags & eflag::DAMAGE_STEP == 0
                {
                    return false;
                }
                if !(1134..=1136).contains(&code)
                    && phase == c::PHASE_DAMAGE_CAL
                    && flags & eflag::DAMAGE_CAL == 0
                {
                    return false;
                }
            }
            if u64::from(k.location) == c::LOCATION_OVERLAY {
                return false;
            }
            if kind & c::EFFECT_TYPE_FIELD != 0
                && k.controller.map_or(PLAYER_NONE, |p| p.id()) != player
                && flags & (eflag::BOTH_SIDE | eflag::EVENT_PLAYER) == 0
            {
                return false;
            }
            if !self.field.is_flag(c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE)
                && !self.field.is_flag(c::DUEL_RETURN_TO_DECK_TRIGGERS)
                && (u64::from(k.location) == c::LOCATION_DECK
                    || (u64::from(k.location) == c::LOCATION_EXTRA
                        && k.position & c::POS_FACEDOWN as u32 != 0))
            {
                if kind & c::EFFECT_TYPE_SINGLE != 0 && u64::from(code) != c::EVENT_TO_DECK {
                    return false;
                }
                if kind & c::EFFECT_TYPE_FIELD != 0
                    && u64::from(range) & (c::LOCATION_DECK | c::LOCATION_EXTRA) == 0
                {
                    return false;
                }
            }
            if k.status & c::STATUS_FORBIDDEN as u32 != 0 {
                return false;
            }
            if self
                .card_is_affected_by_effect(handler, c::EFFECT_CANNOT_TRIGGER as u32)
                .is_some()
            {
                return false;
            }
        }
        let (old_effect, old_player) = (self.core.reason_effect, self.core.reason_player);
        self.core.reason_effect = Some(e);
        self.core.reason_player = player;
        let mut result = true;
        if kind & c::EFFECT_TYPE_CONTINUOUS == 0 {
            result = self.effect_is_action_check(e, player);
        }
        if result {
            result = self.effect_is_activate_ready(
                e,
                player,
                evt,
                neglect_cond,
                neglect_cost,
                neglect_target,
            );
        }
        self.core.reason_effect = old_effect;
        self.core.reason_player = old_player;
        result
    }

    /// The `EFFECT_TYPE_ACTIVATE` branch of `effect::is_activateable`, for the Spell cards
    /// [`Duel::effect_is_supported`] admits (no unique, `EFFECT_FLAG_LIMIT_ZONE`, Field, Pendulum
    /// or Counter cards, and no continuous trap whose `get_cteffect` could allow a Damage Step
    /// activation).
    fn activate_card_checks(
        &mut self,
        e: EffectId,
        handler: CardId,
        player: u8,
        neglect_loc: bool,
        evt: &TEvent,
    ) -> bool {
        let (flags, code, value) = {
            let d = &self.effects[e.0 as usize];
            (d.flag[0], d.code, d.value)
        };
        let (controller, location, position, htype) = {
            let k = &self.cards[handler.0 as usize];
            (
                k.controller.map_or(PLAYER_NONE, |p| p.id()),
                u64::from(k.location),
                k.position,
                u64::from(k.data.card_type),
            )
        };
        if controller != player && flags & eflag::BOTH_SIDE == 0 {
            return false;
        }
        let phase = u64::from(self.infos.phase);
        // Counter Traps are exempt from the Damage Step restriction
        if htype & c::TYPE_COUNTER == 0
            && ((!(1132..=1149).contains(&code)
                && phase == c::PHASE_DAMAGE
                && flags & eflag::DAMAGE_STEP == 0
                && !self.get_cteffect(e, player, false))
                || (!(1134..=1136).contains(&code)
                    && phase == c::PHASE_DAMAGE_CAL
                    && flags & eflag::DAMAGE_CAL == 0
                    && !self.get_cteffect(e, player, false)))
        {
            return false;
        }
        let limit_zone = flags & eflag::LIMIT_ZONE != 0;
        let mut zone = 0xffu32;
        if htype & (c::TYPE_FIELD | c::TYPE_PENDULUM) == 0 && limit_zone {
            zone = self.effect_limit_zone(e, player, evt);
            if zone == 0 {
                return false;
            }
        }
        if location == c::LOCATION_SZONE {
            if position & c::POS_FACEUP as u32 != 0 {
                return false;
            }
            if self.cards[handler.0 as usize].equiping_target.is_some() {
                return false;
            }
            if htype & (c::TYPE_FIELD | c::TYPE_PENDULUM) == 0
                && limit_zone
                && zone & (1u32 << self.cards[handler.0 as usize].sequence) == 0
            {
                return false;
            }
        } else {
            let v = value as u32;
            let skip = (htype & c::TYPE_FIELD != 0 && !limit_zone && value <= 0)
                || (!limit_zone && v & (c::LOCATION_FZONE | c::LOCATION_HAND) as u32 != 0);
            if !skip {
                if !limit_zone && v & c::LOCATION_MZONE as u32 != 0 {
                    let (count, _) = self.useable_count_card(
                        Some(handler),
                        player,
                        c::LOCATION_MZONE as u8,
                        player,
                        crate::zones::LOCATION_REASON_TOFIELD,
                        0xff,
                    );
                    if count <= 0 {
                        return false;
                    }
                } else if htype & c::TYPE_PENDULUM != 0
                    || (!limit_zone && v & c::LOCATION_PZONE as u32 != 0)
                {
                    let pl = crate::types::Player::from_id(player).expect("a player");
                    if !self.field.pzone_useable(pl, 0) && !self.field.pzone_useable(pl, 1) {
                        return false;
                    }
                } else {
                    let (count, _) = self.useable_count_other(
                        Some(handler),
                        player,
                        c::LOCATION_SZONE as u8,
                        player,
                        crate::zones::LOCATION_REASON_TOFIELD,
                        zone,
                    );
                    if count <= 0 {
                        return false;
                    }
                }
            }
        }
        // activating in the hand or in the turn it was set
        let mut ecode = 0;
        if location == c::LOCATION_HAND && !neglect_loc {
            if htype & c::TYPE_TRAP != 0 {
                ecode = c::EFFECT_TRAP_ACT_IN_HAND;
            } else if htype & c::TYPE_SPELL != 0 && self.infos.turn_player.id() != player {
                if htype & c::TYPE_QUICKPLAY != 0
                    || self
                        .card_is_affected_by_effect(handler, c::EFFECT_BECOME_QUICK as u32)
                        .is_some()
                {
                    ecode = c::EFFECT_QP_ACT_IN_NTPHAND;
                } else {
                    return false;
                }
            }
        } else if location == c::LOCATION_SZONE {
            let set_turn = self.cards[handler.0 as usize].status & c::STATUS_SET_TURN as u32 != 0;
            let quick = htype & c::TYPE_QUICKPLAY != 0
                || self
                    .card_is_affected_by_effect(handler, c::EFFECT_BECOME_QUICK as u32)
                    .is_some();
            if htype & c::TYPE_TRAP != 0 && set_turn {
                ecode = c::EFFECT_TRAP_ACT_IN_SET_TURN;
            }
            if htype & c::TYPE_SPELL != 0 && quick && set_turn {
                ecode = c::EFFECT_QP_ACT_IN_SET_TURN;
            }
        }
        if ecode != 0 {
            let effs = self.card_filter_effect(handler, ecode as u32, true);
            let mut available = false;
            for x in effs {
                if self.effect_check_count_limit(x, player) {
                    available = true;
                    break;
                }
            }
            if !available {
                return false;
            }
        }
        if self.cards[handler.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        self.card_is_affected_by_effect(handler, c::EFFECT_CANNOT_TRIGGER as u32)
            .is_none()
    }

    /// Upstream: `card::is_capable_be_effect_target(core.reason_effect, core.reason_player)`.
    pub(crate) fn card_can_be_effect_target(&mut self, card: CardId) -> bool {
        let reason_effect = self.core.reason_effect;
        self.card_can_be_effect_target_by(card, reason_effect)
    }

    /// Upstream: `card::is_capable_be_effect_target(peffect, ...)`.
    pub(crate) fn card_can_be_effect_target_by(
        &mut self,
        card: CardId,
        effect: Option<crate::ids::EffectId>,
    ) -> bool {
        let k = &self.cards[card.0 as usize];
        if k.status & (c::STATUS_SUMMONING | c::STATUS_BATTLE_DESTROYED) as u32 != 0 {
            return false;
        }
        let loc = u64::from(k.location);
        if loc & (c::LOCATION_DECK | c::LOCATION_EXTRA | c::LOCATION_HAND) != 0 {
            return false;
        }
        if u64::from(k.data.card_type) & c::TYPE_TOKEN != 0 && loc & c::LOCATION_ONFIELD == 0 {
            return false;
        }
        let player = i64::from(self.core.reason_player);
        for peff in self.card_filter_effect(card, c::EFFECT_CANNOT_BE_EFFECT_TARGET as u32, false) {
            // `effect::get_value(peffect, 1)`: the function gets `(this, reason effect, player)`
            if self.effect_get_value_args(
                peff,
                &[
                    crate::effects::CArg::Effect(effect),
                    crate::effects::CArg::Int(player),
                ],
            ) != 0
            {
                return false;
            }
        }
        let handler = effect
            .and_then(|e| self.effect_get_handler(e))
            .expect("targeting needs a reason effect");
        for peff in
            self.card_filter_effect(handler, c::EFFECT_CANNOT_SELECT_EFFECT_TARGET as u32, false)
        {
            if self.effect_get_value_args(
                peff,
                &[
                    crate::effects::CArg::Effect(effect),
                    crate::effects::CArg::Card(card),
                ],
            ) != 0
            {
                return false;
            }
        }
        true
    }

    /// The bookkeeping of `Duel.SelectTarget` / `Duel.SetTargetCard` after the player chose: `get_chain(0)` gets the
    /// targets, each card is related to the link, and `MSG_BECOME_TARGET` is sent for
    /// `EFFECT_FLAG_CARD_TARGET` effects. For a continuous effect (a replace effect: `get_chain(0)` is the newest link of
    /// `continuous_chain`) the cards are only collected (`SetTargetCard` with a Group assigns the whole container) and the
    /// target group is returned.
    pub(crate) fn chain_add_targets(
        &mut self,
        cards: &[CardId],
        one_message: bool,
        group_arg: bool,
    ) -> Option<Option<GroupId>> {
        let slot = self.chain_index(0)?;
        let group = match self.chain_at(slot).target_cards {
            Some(g) => g,
            None => {
                self.groups.push(crate::script::GroupData::new(Vec::new()));
                let g =
                    GroupId(u32::try_from(self.groups.len() - 1).expect("group count fits u32"));
                self.groups[g.0 as usize].read_only = true;
                self.chain_at_mut(slot).target_cards = Some(g);
                g
            }
        };
        let (e, id) = (
            self.chain_at(slot).triggering_effect,
            self.chain_at(slot).chain_id,
        );
        if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_CONTINUOUS != 0 {
            if one_message && group_arg {
                self.groups[group.0 as usize].container.clear();
            }
            for &card in cards {
                self.groups[group.0 as usize].insert(card);
            }
            return Some(Some(group));
        }
        for &card in cards {
            self.groups[group.0 as usize].insert(card);
        }
        let card_target = self.effects[e.0 as usize].flag[0] & eflag::CARD_TARGET != 0;
        let mut sorted = cards.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        for &card in &sorted {
            self.cards[card.0 as usize].relate_effect.insert((e, id));
        }
        if card_target {
            if one_message {
                let cards = &self.cards;
                emit!(self, |w| {
                    w.u8(c::MSG_BECOME_TARGET as u8).u32(sorted.len() as u32);
                    for &card in &sorted {
                        cards[card.0 as usize].write_info_location(w);
                    }
                });
            } else {
                for &card in &sorted {
                    let k = &self.cards[card.0 as usize];
                    emit!(self, |w| {
                        w.u8(c::MSG_BECOME_TARGET as u8).u32(1);
                        k.write_info_location(w);
                    });
                }
            }
        }
        Some(None)
    }

    /// Upstream: `effect::get_owner_player`.
    pub(crate) fn effect_get_owner_player(&self, e: EffectId) -> u8 {
        let d = &self.effects[e.0 as usize];
        if d.effect_owner != PLAYER_NONE {
            return d.effect_owner;
        }
        d.owner
            .and_then(|o| self.cards[o.0 as usize].controller)
            .map_or(PLAYER_NONE, |p| p.id())
    }

    /// Upstream: `effect::is_in_range_of_symbolic_mzone`.
    pub(crate) fn effect_in_symbolic_mzone_range(&self, e: EffectId, card: CardId) -> bool {
        let range = u64::from(self.effects[e.0 as usize].range);
        if range & (c::LOCATION_MMZONE | c::LOCATION_EMZONE) == 0 {
            return true;
        }
        let k = &self.cards[card.0 as usize];
        !k.is_location(u16::try_from(c::LOCATION_MZONE).expect("fits"))
            || k.is_location(self.effects[e.0 as usize].range)
    }

    // ---- events ----

    /// A read-only group for an event, visible to scripts (`eg`). Upstream: `pduel->new_group`
    /// followed by `is_readonly = true`; the event keeps it alive, so it is registered strongly.
    pub(crate) fn new_event_group(&mut self, cards: Vec<CardId>) -> GroupId {
        self.groups.push(crate::script::GroupData::new(cards));
        let id = GroupId(u32::try_from(self.groups.len() - 1).expect("group count fits u32"));
        self.groups[id.0 as usize].read_only = true;
        let handle =
            self.lua_mut()
                .register_object(crate::script::lua::ObjKind::Group, id.0, false);
        self.groups[id.0 as usize].lua = handle;
        id
    }

    /// Upstream: `field::raise_event(card*, ...)`: the card is wrapped in a read-only group.
    pub(crate) fn raise_event(
        &mut self,
        event_card: Option<CardId>,
        code: u32,
        reason_effect: Option<EffectId>,
        reason: u32,
        reason_player: u8,
        event_player: u8,
        event_value: u32,
    ) {
        let cards = event_card.map(|c| vec![c]);
        self.raise_event_cards(
            cards,
            code,
            reason_effect,
            reason,
            reason_player,
            event_player,
            event_value,
        );
    }

    /// Upstream: `field::raise_event(card_set, ...)`; `None` is the null-card form.
    pub(crate) fn raise_event_cards(
        &mut self,
        cards: Option<Vec<CardId>>,
        code: u32,
        reason_effect: Option<EffectId>,
        reason: u32,
        reason_player: u8,
        event_player: u8,
        event_value: u32,
    ) {
        let event_cards = cards.map(|cs| self.new_event_group(cs));
        self.events.queue_event.push(TEvent {
            trigger_card: None,
            event_cards,
            reason_effect,
            event_code: code,
            event_value,
            reason,
            event_player,
            reason_player,
            global_id: self.infos.event_id,
        });
    }

    /// Upstream: `field::raise_single_event`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn raise_single_event(
        &mut self,
        trigger_card: CardId,
        event_cards: Option<Vec<CardId>>,
        code: u32,
        reason_effect: Option<EffectId>,
        reason: u32,
        reason_player: u8,
        event_player: u8,
        event_value: u32,
    ) {
        let event_cards = event_cards.map(|cs| self.new_event_group(cs));
        self.events.single_event.push(TEvent {
            trigger_card: Some(trigger_card),
            event_cards,
            reason_effect,
            event_code: code,
            event_value,
            reason,
            event_player,
            reason_player,
            global_id: self.infos.event_id,
        });
    }

    /// Upstream: `field::process_single_event`: the effects of the cards an event was raised on.
    /// Not modelled: the delayed Flip bookkeeping (`flip_delayed`) and the
    pub(crate) fn process_single_event(&mut self) {
        let events = std::mem::take(&mut self.events.single_event);
        if events.is_empty() {
            return;
        }
        let (mut tp, mut ntp): (Vec<Chain>, Vec<Chain>) = (Vec::new(), Vec::new());
        for ev in &events {
            let card = ev.trigger_card.expect("a single event has a card");
            let effects: Vec<EffectId> = self.cards[card.0 as usize]
                .effects
                .single
                .range(ev.event_code);
            for e in effects {
                self.process_single_event_effect(e, ev, &mut tp, &mut ntp);
            }
            for material in self.cards[card.0 as usize].xyz_materials.clone() {
                for e in self.cards[material.0 as usize]
                    .effects
                    .xmaterial
                    .range(ev.event_code)
                {
                    if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_FIELD != 0 {
                        continue;
                    }
                    self.process_single_event_effect(e, ev, &mut tp, &mut ntp);
                }
            }
        }
        for ch in tp.into_iter().chain(ntp) {
            self.core.chains.sub_solving_continuous.push(ch);
            self.proc.emplace(Unit::SolveContinuous {
                reason_effect: None,
                reason_player: 0,
            });
        }
    }

    /// Upstream: `field::process_single_event(effect*, const tevent&, chain_list&, chain_list&)`.
    fn process_single_event_effect(
        &mut self,
        e: EffectId,
        ev: &TEvent,
        tp: &mut Vec<Chain>,
        ntp: &mut Vec<Chain>,
    ) {
        let (kind, flags) = {
            let d = &self.effects[e.0 as usize];
            (u64::from(d.kind), d.flag[0])
        };
        if kind & c::EFFECT_TYPE_ACTIONS == 0 {
            return;
        }
        if kind & c::EFFECT_TYPE_FLIP != 0
            && u64::from(ev.event_value) & (c::NO_FLIP_EFFECT >> 16) != 0
        {
            return;
        }
        if kind & c::EFFECT_TYPE_CONTINUOUS != 0 {
            let mut owner_player = self.effect_handler_player(e);
            if flags & eflag::EVENT_PLAYER != 0 && ev.event_player <= 1 {
                owner_player = ev.event_player;
            }
            if self.effect_is_activateable(e, owner_player, ev, [false; 5]) {
                let mut ch = Chain::new(e);
                ch.chain_id = 0;
                ch.triggering_player = owner_player;
                ch.evt = ev.clone();
                let delayed = flags & eflag::DELAY != 0
                    && (self.core.chains.chain_solving || self.core.chains.conti_solving);
                match (delayed, owner_player == self.infos.turn_player.id()) {
                    (true, true) => self.core.chains.delayed_continuous_tp.push(ch),
                    (true, false) => self.core.chains.delayed_continuous_ntp.push(ch),
                    (false, true) => tp.push(ch),
                    (false, false) => ntp.push(ch),
                }
            }
            return;
        }
        let handler = self
            .effect_get_handler(e)
            .expect("a card effect has a handler");
        let controller = self.cards[handler.0 as usize]
            .controller
            .map_or(PLAYER_NONE, |p| p.id());
        if !self.effect_is_condition_check(e, controller, ev) {
            return;
        }
        self.effect_set_activate_location(e);
        let mut ch = Chain::new(e);
        ch.flag = 0;
        ch.chain_id = u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
        ch.event_id = ev.global_id;
        ch.evt = ev.clone();
        self.chain_set_triggering_state(&mut ch, handler);
        ch.triggering_player = if flags & eflag::EVENT_PLAYER != 0 && ev.event_player <= 1 {
            ev.event_player
        } else if u64::from(self.cards[handler.0 as usize].reason) & c::REASON_TEMPORARY != 0 {
            self.cards[handler.0 as usize]
                .previous
                .controller
                .map_or(PLAYER_NONE, |p| p.id())
        } else {
            ch.triggering_controler
        };
        self.effect_set_active_type(e);
        self.cards[handler.0 as usize]
            .relate_effect
            .insert((e, ch.chain_id));
        if let Some(deffect) =
            self.card_is_affected_by_effect(handler, c::EFFECT_DISABLE_EFFECT as u32)
        {
            self.add_disable_chain_mark(handler, deffect, ch.chain_id, false);
        }
        let delayed_flip = self.core.adjust.flip_delayed
            && ev.event_code == u32::try_from(c::EVENT_FLIP).expect("fits");
        match (kind & c::EFFECT_TYPE_TRIGGER_O != 0, delayed_flip) {
            (true, true) => self.core.triggers.new_ochain_b.push(ch),
            (false, true) => self.core.triggers.new_fchain_b.push(ch),
            (true, false) => self.core.triggers.new_ochain.push(ch),
            (false, false) => self.core.triggers.new_fchain.push(ch),
        }
    }

    /// Upstream: `field::process_instant_event`. Continuous effects, `EFFECT_TYPE_QUICK_F` and
    /// `EFFECT_TYPE_QUICK_O` effects keyed by a raised event are not modelled: one registered
    /// under a raised event code stops the duel. Field triggers are queued as pending chains.
    pub(crate) fn process_instant_event(&mut self) {
        if self.events.queue_event.is_empty() {
            return;
        }
        let queued = std::mem::take(&mut self.events.queue_event);
        let (mut tp, mut ntp) = (
            std::mem::take(&mut self.core.triggers.scratch_tp),
            std::mem::take(&mut self.core.triggers.scratch_ntp),
        );
        for ev in &queued {
            let code = ev.event_code;
            // continuous effects
            for e in self.field.effects.continuous.range(code) {
                let mut owner_player = self.effect_handler_player(e);
                let flags = self.effects[e.0 as usize].flag[0];
                if flags & eflag::EVENT_PLAYER != 0
                    && (ev.event_player == 0 || ev.event_player == 1)
                {
                    owner_player = ev.event_player;
                }
                if self.effect_is_activateable(e, owner_player, ev, [false; 5]) {
                    let mut ch = Chain::new(e);
                    ch.chain_id = 0;
                    ch.triggering_player = owner_player;
                    ch.evt = ev.clone();
                    let turn_player = self.infos.turn_player.id();
                    let delayed = flags & eflag::DELAY != 0
                        && (self.core.chains.chain_solving || self.core.chains.conti_solving);
                    match (delayed, owner_player == turn_player) {
                        (true, true) => self.core.chains.delayed_continuous_tp.push(ch),
                        (true, false) => self.core.chains.delayed_continuous_ntp.push(ch),
                        (false, true) => tp.push(ch),
                        (false, false) => ntp.push(ch),
                    }
                }
            }
            if u64::from(code) == c::EVENT_ADJUST
                || u64::from(code) == c::EVENT_BREAK_EFFECT
                || (u64::from(code) & 0xffff_f000) == c::EVENT_PHASE_START
            {
                continue;
            }
            for (forced, list) in [
                (true, self.field.effects.trigger_f.range(code)),
                (false, self.field.effects.trigger_o.range(code)),
            ] {
                for e in list {
                    self.queue_trigger(e, ev, forced);
                }
            }
            // instant_f
            for e in self.field.effects.quick_f.range(code) {
                let handler = self
                    .effect_get_handler(e)
                    .expect("a quick effect has a handler");
                self.effect_set_activate_location(e);
                let controller = self.cards[handler.0 as usize]
                    .controller
                    .map_or(PLAYER_NONE, |p| p.id());
                if self.effect_is_activateable(e, controller, ev, [false; 5]) {
                    let mut ch = Chain::new(e);
                    ch.flag = 0;
                    ch.chain_id =
                        u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                    ch.evt = ev.clone();
                    self.chain_set_triggering_state(&mut ch, handler);
                    ch.triggering_player =
                        if self.effects[e.0 as usize].flag[0] & eflag::EVENT_PLAYER != 0
                            && ev.event_player <= 1
                        {
                            ev.event_player
                        } else {
                            controller
                        };
                    self.cards[handler.0 as usize]
                        .relate_effect
                        .insert((e, ch.chain_id));
                    match self
                        .core
                        .triggers
                        .quick_f_chain
                        .iter_mut()
                        .find(|(k, _)| *k == e)
                    {
                        Some(slot) => slot.1 = ch,
                        None => {
                            self.core.triggers.quick_f_chain.push((e, ch));
                            self.core.triggers.quick_f_chain.sort_by_key(|(k, _)| k.0);
                        }
                    }
                }
            }
            self.events.delayed_activate_event.push(ev.clone());
            // delayed quick effect
            for e in self.field.effects.quick_o.range(code) {
                let handler = self
                    .effect_get_handler(e)
                    .expect("a quick effect has a handler");
                let controller = self.cards[handler.0 as usize]
                    .controller
                    .map_or(PLAYER_NONE, |p| p.id());
                if self.effects[e.0 as usize].flag[0] & eflag::DELAY != 0
                    && self.effect_is_condition_check(e, controller, ev)
                    && !self
                        .core
                        .triggers
                        .delayed_quick_tmp
                        .iter()
                        .any(|(k, kev)| *k == e && kev == ev)
                {
                    self.core.triggers.delayed_quick_tmp.push((e, ev.clone()));
                }
            }
        }
        for ch in tp.drain(..).chain(ntp.drain(..)) {
            self.core.chains.sub_solving_continuous.push(ch);
            self.proc.emplace(Unit::SolveContinuous {
                reason_effect: None,
                reason_player: 0,
            });
        }
        (
            self.core.triggers.scratch_tp,
            self.core.triggers.scratch_ntp,
        ) = (tp, ntp);
        self.events.instant_event.extend(queued);
    }

    /// Upstream: `field::process(Processors::SolveContinuous&)`.
    pub(crate) fn solve_continuous(
        &mut self,
        reason_effect: &mut Option<EffectId>,
        reason_player: &mut u8,
        state: SolveContinuousStep,
    ) -> Flow {
        let ends_conti = |d: &crate::script::effect::EffectData| {
            d.flag[0] & eflag::DELAY != 0
                || (u64::from(d.code) & 0xffff_f000 == 0
                    && u64::from(d.code) & (c::EVENT_PHASE | c::EVENT_PHASE_START) != 0)
        };
        match state {
            SolveContinuousStep::Begin => {
                let sub = std::mem::take(&mut self.core.chains.sub_solving_continuous);
                for ch in sub.into_iter().rev() {
                    self.core.chains.solving_continuous.insert(0, ch);
                }
                // only the scalars are copied out; the one full `Chain` clone is the one pushed to `continuous_chain`
                let (e, clit_player) = (
                    self.core.chains.solving_continuous[0].triggering_effect,
                    self.core.chains.solving_continuous[0].triggering_player,
                );
                if !self.effect_check_count_limit(e, clit_player) {
                    self.core.chains.solving_continuous.remove(0);
                    return Flow::Done;
                }
                let evt = self.core.chains.solving_continuous[0].evt.clone();
                let pushed = self.core.chains.solving_continuous[0].clone();
                self.core.chains.continuous_chain.push(pushed);
                if ends_conti(&self.effects[e.0 as usize]) {
                    self.core.chains.conti_solving = true;
                }
                *reason_effect = self.core.reason_effect;
                *reason_player = self.core.reason_player;
                if self.effects[e.0 as usize].target == 0 {
                    return Flow::Next;
                }
                self.events.sub_solving_event.push(evt);
                self.proc.emplace(Unit::ExecuteTarget {
                    effect: e,
                    player: clit_player,
                });
                Flow::Next
            }
            SolveContinuousStep::Wait => Flow::Next,
            SolveContinuousStep::Select => {
                let (e, clit_player) = (
                    self.core.chains.solving_continuous[0].triggering_effect,
                    self.core.chains.solving_continuous[0].triggering_player,
                );
                if self.effects[e.0 as usize].operation == 0 {
                    return Flow::Next;
                }
                self.effect_dec_count(e, clit_player);
                let evt = self.core.chains.solving_continuous[0].evt.clone();
                self.events.sub_solving_event.push(evt);
                self.proc.emplace(Unit::ExecuteOperation {
                    effect: e,
                    player: clit_player,
                });
                Flow::Next
            }
            SolveContinuousStep::Resolve => {
                let e = self.core.chains.solving_continuous[0].triggering_effect;
                self.core.reason_effect = *reason_effect;
                self.core.reason_player = *reason_player;
                self.core.chains.continuous_chain.pop();
                self.core.chains.solving_continuous.remove(0);
                if ends_conti(&self.effects[e.0 as usize]) {
                    self.core.chains.conti_solving = false;
                    self.adjust_all();
                    return Flow::Next;
                }
                Flow::Done
            }
            SolveContinuousStep::Clean => {
                let tp = self.infos.turn_player.id();
                if self.core.chains.conti_player == PLAYER_NONE {
                    self.core.chains.conti_player = tp;
                }
                if self.core.chains.conti_player == tp {
                    if self.core.chains.delayed_continuous_tp.is_empty() {
                        self.core.chains.conti_player = 1 - tp;
                    } else {
                        let ch = self.core.chains.delayed_continuous_tp.remove(0);
                        self.core.chains.sub_solving_continuous.push(ch);
                        self.proc.emplace(Unit::SolveContinuous {
                            reason_effect: None,
                            reason_player: 0,
                        });
                    }
                }
                if self.core.chains.conti_player == 1 - tp {
                    if !self.core.chains.delayed_continuous_ntp.is_empty() {
                        let ch = self.core.chains.delayed_continuous_ntp.remove(0);
                        self.core.chains.sub_solving_continuous.push(ch);
                        self.proc.emplace(Unit::SolveContinuous {
                            reason_effect: None,
                            reason_player: 0,
                        });
                    } else if !self.core.chains.delayed_continuous_tp.is_empty() {
                        self.core.chains.conti_player = tp;
                        let ch = self.core.chains.delayed_continuous_tp.remove(0);
                        self.core.chains.sub_solving_continuous.push(ch);
                        self.proc.emplace(Unit::SolveContinuous {
                            reason_effect: None,
                            reason_player: 0,
                        });
                    } else {
                        self.core.chains.conti_player = PLAYER_NONE;
                    }
                }
                Flow::Done
            }
            SolveContinuousStep::Finish => Flow::Done,
        }
    }

    /// The body of `process_instant_event`'s trigger loops for one effect and event.
    fn queue_trigger(&mut self, e: EffectId, ev: &TEvent, forced: bool) {
        let handler = self
            .effect_get_handler(e)
            .expect("a field trigger has a handler");
        let controller = self.cards[handler.0 as usize]
            .controller
            .map_or(PLAYER_NONE, |p| p.id());
        let (flags, flag2, range) = {
            let d = &self.effects[e.0 as usize];
            (d.flag[0], d.flag[1], u64::from(d.range))
        };
        let enabled =
            u64::from(self.cards[handler.0 as usize].status) & c::STATUS_EFFECT_ENABLED != 0;
        let act = enabled && self.effect_is_condition_check(e, controller, ev);
        if forced && !act {
            return;
        }
        let was_just_sent = flag2 & eflag::FLAG2_CHECK_SIMULTANEOUS != 0
            && self.core.chains.just_sent_cards.contains(&handler);
        if was_just_sent && range & c::LOCATION_HAND == 0 {
            return;
        }
        if !forced && range & c::LOCATION_HAND == 0 && !act {
            return;
        }
        self.effect_set_activate_location(e);
        let mut ch = Chain::new(e);
        ch.was_just_sent = was_just_sent;
        ch.flag = 0;
        ch.chain_id = u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
        ch.event_id = ev.global_id;
        ch.evt = ev.clone();
        self.chain_set_triggering_state(&mut ch, handler);
        ch.triggering_player = if flags & eflag::EVENT_PLAYER != 0 && ev.event_player <= 1 {
            ev.event_player
        } else {
            controller
        };
        if forced
            || flags & eflag::FIELD_ONLY != 0
            || range & c::LOCATION_HAND == 0
            || (range & u64::from(self.cards[handler.0 as usize].location) != 0 && act)
        {
            self.cards[handler.0 as usize]
                .relate_effect
                .insert((e, ch.chain_id));
        }
        if forced {
            self.core.triggers.new_fchain.push(ch);
        } else {
            self.core.triggers.new_ochain.push(ch);
        }
    }

    // ---- units ----

    /// Upstream: `field::process(Processors::ExecuteCost&)`.
    pub(crate) fn execute_cost(&mut self, effect: EffectId, player: u8, step: u16) -> Flow {
        self.execute_function(effect, player, step, FunctionKind::Cost)
    }

    /// Upstream: `field::process(Processors::ExecuteOperation&)`.
    pub(crate) fn execute_operation(&mut self, effect: EffectId, player: u8, step: u16) -> Flow {
        self.execute_function(effect, player, step, FunctionKind::Operation)
    }

    /// `core.solving_event.splice(core.solving_event.begin(), core.sub_solving_event)`.
    fn splice_sub_solving_event(&mut self) {
        let moved: Vec<TEvent> = std::mem::take(&mut self.events.sub_solving_event);
        for e in moved.into_iter().rev() {
            self.events.solving_event.insert(0, e);
        }
    }

    /// The shared body of `ExecuteCost` and `ExecuteOperation`: run the effect's function as a
    /// coroutine with `(effect, player, event_cards, event_player, event_value, reason_effect,
    /// reason, reason_player[, chk = 1])`, resuming it while it yields.
    fn execute_function(
        &mut self,
        effect: EffectId,
        player: u8,
        step: u16,
        kind: FunctionKind,
    ) -> Flow {
        let d = &self.effects[effect.0 as usize];
        let function = match kind {
            FunctionKind::Cost => d.cost,
            FunctionKind::Target => d.target,
            FunctionKind::Operation => d.operation,
        };
        let chk = kind != FunctionKind::Operation;
        if function == 0 {
            self.core.proc_params.clear();
            self.splice_sub_solving_event();
            if !self.events.solving_event.is_empty() {
                self.events.solving_event.remove(0);
            }
            return Flow::Done;
        }
        if step == 0 {
            self.splice_sub_solving_event();
            if self.core.adjust.check_level == 0 {
                self.core.adjust.shuffle_deck_check = [false; 2];
                self.core.adjust.shuffle_hand_check = [false; 2];
            }
            self.core
                .adjust
                .shuffle_check_was_disabled
                .push(self.core.adjust.shuffle_check_disabled);
            self.core.adjust.shuffle_check_disabled = false;
            self.core.adjust.check_level += 1;
        }
        self.core.reason_effect = Some(effect);
        self.core.reason_player = player;
        let evt = self
            .events
            .solving_event
            .first()
            .cloned()
            .unwrap_or_default();
        let (eh, gh, rh) = (
            self.handle_of_effect(Some(effect)),
            self.handle_of_group(evt.event_cards),
            self.handle_of_effect(evt.reason_effect),
        );
        let extra: Vec<(Option<ObjHandle>, Option<i64>, Option<bool>)> =
            std::mem::take(&mut self.core.proc_params)
                .into_iter()
                .map(|p| match p {
                    crate::processor::ProcParam::Card(k) => {
                        (Some(self.cards[k.0 as usize].lua.clone()), None, None)
                    }
                    crate::processor::ProcParam::Group(g) => {
                        (Some(self.handle_of_group(g)), None, None)
                    }
                    crate::processor::ProcParam::Int(v) => (None, Some(v), None),
                    crate::processor::ProcParam::Bool(b) => (None, None, Some(b)),
                    crate::processor::ProcParam::Effect(e) => {
                        (Some(self.handle_of_effect(e)), None, None)
                    }
                })
                .collect();
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let mut params = Vec::with_capacity(9 + extra.len());
            params.extend([
                Param::Object(&eh),
                Param::Int(i64::from(player)),
                Param::Object(&gh),
                Param::Int(i64::from(evt.event_player)),
                Param::Int(i64::from(evt.event_value)),
                Param::Object(&rh),
                Param::Int(i64::from(evt.reason)),
                Param::Int(i64::from(evt.reason_player)),
            ]);
            if chk {
                params.push(Param::Int(1));
            }
            for (h, i, b) in &extra {
                match (h, i, b) {
                    (Some(h), _, _) => params.push(Param::Object(h)),
                    (_, Some(v), _) => params.push(Param::Int(*v)),
                    (_, _, Some(v)) => params.push(Param::Bool(*v)),
                    _ => {}
                }
            }
            lua.call_coroutine(function, &params, step, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(LogKind::Error, &m);
        }
        let value = match result {
            CoroutineStep::Finish(v) => v,
            _ => 0,
        };
        self.set_returns_i32(value as i32);
        if result == CoroutineStep::Yield {
            return Flow::Next;
        }
        self.core.reason_effect = None;
        self.core.reason_player = PLAYER_NONE;
        self.core.adjust.check_level -= 1;
        if self.core.adjust.check_level == 0 {
            for p in [crate::types::Player::One, crate::types::Player::Two] {
                if self.core.adjust.shuffle_hand_check[usize::from(p.id())] {
                    self.shuffle_hand(p);
                }
            }
            for p in [crate::types::Player::One, crate::types::Player::Two] {
                if self.core.adjust.shuffle_deck_check[usize::from(p.id())] {
                    self.shuffle_deck(p);
                }
            }
        }
        self.core.adjust.shuffle_check_disabled = self
            .core
            .adjust
            .shuffle_check_was_disabled
            .pop()
            .unwrap_or(false);
        if !self.events.solving_event.is_empty() {
            self.events.solving_event.remove(0);
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::ExecuteTarget&)`.
    pub(crate) fn execute_target(&mut self, effect: EffectId, player: u8, step: u16) -> Flow {
        self.execute_function(effect, player, step, FunctionKind::Target)
    }

    /// Upstream: `field::process(Processors::AddChain&)`, for effects that are not
    /// `EFFECT_TYPE_ACTIVATE`. Step 5 (`SelectOption` of alternatives) is never reached.
    pub(crate) fn add_chain(&mut self, state: AddChainStep) -> Flow {
        match state {
            AddChainStep::Begin => {
                if self.core.chains.new_chains.is_empty() {
                    return Flow::Done;
                }
                let e = self.core.chains.new_chains[0].triggering_effect;
                self.core.chains.is_activated_effect = false;
                // an activation first looks for effects that allow it out of the usual place
                if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0 {
                    return Flow::goto(AddChainStep::Continuous);
                }
                Flow::Next
            }
            AddChainStep::Check => {
                let player = self.core.chains.new_chains[0].triggering_player;
                let te = self.core.chains.new_chains[0].triggering_effect;
                for peff in self.filter_player_effect(player, c::EFFECT_ACTIVATE_COST) {
                    let (target, operation) = {
                        let d = &self.effects[peff.0 as usize];
                        (d.target, d.operation)
                    };
                    let args = [
                        crate::effects::CArg::Effect(Some(peff)),
                        crate::effects::CArg::Effect(Some(te)),
                        crate::effects::CArg::Int(i64::from(player)),
                    ];
                    if !self.check_condition_args(target, &args) {
                        continue;
                    }
                    if operation != 0 {
                        let evt = self.core.chains.new_chains[0].evt.clone();
                        self.events.sub_solving_event.push(evt);
                        self.core.proc_params = vec![
                            crate::processor::ProcParam::Effect(Some(peff)),
                            crate::processor::ProcParam::Effect(Some(te)),
                            crate::processor::ProcParam::Int(i64::from(player)),
                        ];
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: peff,
                            player,
                        });
                    }
                }
                if !self.core.chains.is_activated_effect {
                    return Flow::Next;
                }
                let e = self.core.chains.new_chains[0].triggering_effect;
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                let (location, controller, htype) = {
                    let k = &self.cards[handler.0 as usize];
                    (
                        u64::from(k.location),
                        k.controller.expect("on the field or in hand"),
                        u64::from(k.data.card_type),
                    )
                };
                let k = &mut self.cards[handler.0 as usize];
                if location == c::LOCATION_HAND {
                    k.status |= c::STATUS_ACT_FROM_HAND as u32;
                } else {
                    k.status &= !(c::STATUS_ACT_FROM_HAND as u32);
                }
                if location == c::LOCATION_SZONE {
                    let reason_player = self.cards[handler.0 as usize]
                        .controller
                        .map_or(PLAYER_NONE, |p| p.id());
                    self.change_position_one(handler, c::POS_FACEUP as u32, reason_player, false);
                } else {
                    let mut zone = 0xffu32;
                    if htype & (c::TYPE_FIELD | c::TYPE_PENDULUM) == 0
                        && self.effects[e.0 as usize].flag[0] & eflag::LIMIT_ZONE != 0
                    {
                        let (tp, evt) = (
                            self.core.chains.new_chains[0].triggering_player,
                            self.core.chains.new_chains[0].evt.clone(),
                        );
                        zone = self.effect_limit_zone(e, tp, &evt);
                        if zone == 0 {
                            return Flow::Done;
                        }
                    }
                    let mut loc = c::LOCATION_SZONE;
                    if self.effects[e.0 as usize].flag[1] & eflag::FLAG2_FORCE_ACTIVATE_LOCATION
                        != 0
                    {
                        // `loc = peffect->get_value()`: the effect names the location it is activated into
                        let value = self.effect_get_value(e, None, &[]);
                        if value == 0 {
                            return Flow::Done;
                        }
                        loc = u64::from(value as u32);
                    } else if location == c::LOCATION_HAND {
                        if htype & c::TYPE_PENDULUM != 0 {
                            loc = c::LOCATION_PZONE;
                        } else if htype & c::TYPE_FIELD != 0 {
                            loc = c::LOCATION_FZONE;
                        }
                    }
                    self.card_enable_field_effect(handler, false);
                    let positions = if loc == c::LOCATION_MZONE {
                        c::POS_FACEUP_ATTACK
                    } else {
                        c::POS_FACEUP
                    } as u32;
                    // `move_to_field(handler, controler, controler, loc, positions, FALSE, 0, zone)`
                    self.move_to_field_symbolic(
                        handler, controller, controller, loc as u16, positions, false, zone,
                    )
                    .expect("the activation location is a zone");
                }
                Flow::Next
            }
            AddChainStep::Activate => {
                let mut clit = self.core.chains.new_chains.remove(0);
                let e = clit.triggering_effect;
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                let kind = u64::from(self.effects[e.0 as usize].kind);
                if kind & c::EFFECT_TYPE_ACTIVATE != 0 {
                    self.chain_set_triggering_state(&mut clit, handler);
                }
                let (code, info) = {
                    let k = &self.cards[handler.0 as usize];
                    (
                        k.data.code,
                        (
                            k.controller.map_or(PLAYER_NONE, |p| p.id()),
                            k.location,
                            k.sequence,
                            k.position,
                        ),
                    )
                };
                let description = self.effects[e.0 as usize].description;
                let depth = u32::try_from(self.core.chains.current_chain.len()).expect("small") + 1;
                let (tc, tl, ts) = (
                    clit.triggering_controler,
                    clit.triggering_location,
                    clit.triggering_sequence,
                );
                emit!(self, |w| {
                    w.u8(c::MSG_CHAINING as u8).u32(code);
                    w.u8(info.0).u8(info.1).u32(info.2).u32(info.3);
                    w.u8(tc).u8(tl as u8).u32(ts).u64(description).u32(depth);
                });
                self.clear_chain_limit();
                let mut ctype = self.card_get_type(handler);
                if u64::from(ctype) & (c::TYPE_TRAP | c::TYPE_MONSTER)
                    == c::TYPE_TRAP | c::TYPE_MONSTER
                {
                    ctype -= c::TYPE_TRAP as u32;
                }
                self.effects[e.0 as usize].card_type = ctype;
                if self.field.is_flag(c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE) {
                    if !(kind & c::EFFECT_TYPE_CONTINUOUS == 0 && kind & c::EFFECT_TYPE_SINGLE != 0)
                    {
                        self.effect_set_active_type(e);
                    }
                } else {
                    self.effect_set_active_type(e);
                }
                self.effects[e.0 as usize].active_handler = self.effects[e.0 as usize]
                    .handler
                    .and_then(|h| self.cards[h.0 as usize].overlay_target);
                clit.chain_count = u8::try_from(self.core.chains.current_chain.len())
                    .expect("chain depth fits u8")
                    + 1;
                clit.target_cards = None;
                clit.target_player = PLAYER_NONE;
                clit.target_param = 0;
                clit.disable_reason = None;
                clit.disable_player = PLAYER_NONE;
                clit.replace_op = 0;
                if u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_HAND {
                    clit.flag |= CHAIN_HAND_EFFECT;
                }
                let (id, player, count) = (clit.chain_id, clit.triggering_player, clit.chain_count);
                self.core.chains.current_chain.push(clit);
                let counters = self.check_chain_counter(e, player, count);
                self.core
                    .chains
                    .current_chain
                    .last_mut()
                    .expect("just pushed")
                    .applied_chain_counters = counters;
                let (flags, ecode) = (
                    self.effects[e.0 as usize].flag[0],
                    self.effects[e.0 as usize].code,
                );
                if flags & eflag::FIELD_ONLY == 0
                    && (kind & 0x2a0 == 0 || (u64::from(ecode) & 0xffff_f000) == c::EVENT_PHASE)
                {
                    self.cards[handler.0 as usize].relate_effect.insert((e, id));
                }
                self.effects[e.0 as usize].effect_owner = player;
                if flags & eflag::FIELD_ONLY == 0
                    && self.cards[handler.0 as usize]
                        .relate_effect
                        .contains(&(e, id))
                {
                    if let Some(deffect) =
                        self.card_is_affected_by_effect(handler, c::EFFECT_DISABLE_EFFECT as u32)
                    {
                        self.add_disable_chain_mark(handler, deffect, id, true);
                    }
                }
                Flow::Next
            }
            AddChainStep::Limit => {
                let clit = self.core.chains.current_chain.last().expect("chained");
                let (player, e) = (clit.triggering_player, clit.triggering_effect);
                if !self.field.is_flag(c::DUEL_USE_TRAPS_IN_NEW_CHAIN)
                    && self.get_cteffect(e, player, true)
                {
                    let phase = u64::from(self.infos.phase);
                    let flags = self.effects[e.0 as usize].flag[0];
                    let damage_step = phase == c::PHASE_DAMAGE && flags & eflag::DAMAGE_STEP == 0;
                    let damage_cal = phase == c::PHASE_DAMAGE_CAL && flags & eflag::DAMAGE_CAL == 0;
                    if damage_step || damage_cal {
                        self.set_returns_i32(1);
                        return Flow::Next;
                    }
                    let handler = self
                        .effect_get_handler(e)
                        .expect("a chained effect has a handler");
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player: crate::types::Player::from_id(player).expect("a player"),
                        description: 94,
                        card: handler,
                    });
                } else {
                    self.set_returns_i32(0);
                }
                Flow::Next
            }
            AddChainStep::Reserve => {
                if self.returns_i32() == 0 {
                    self.core.chains.select_chains.clear();
                    self.core.selection.select_options.clear();
                    return Flow::goto(AddChainStep::Cost);
                }
                if self.core.chains.select_chains.len() > 1 {
                    let player = self
                        .core
                        .chains
                        .current_chain
                        .last()
                        .expect("chained")
                        .triggering_player;
                    self.proc.emplace(Unit::SelectOption {
                        player: crate::types::Player::from_id(player).expect("a player"),
                    });
                } else {
                    self.set_returns_i32(0);
                }
                Flow::Next
            }
            AddChainStep::Pick => {
                // the Continuous Trap's own trigger or quick effect takes the activation's place
                let picked = usize::try_from(self.returns_i32()).unwrap_or(0);
                let ch = self.core.chains.select_chains[picked].clone();
                let (player, chain_id) = {
                    let clit = self.core.chains.current_chain.last().expect("chained");
                    (clit.triggering_player, clit.chain_id)
                };
                let fe = ch.triggering_effect;
                let handler = self
                    .effect_get_handler(fe)
                    .expect("a chained effect has a handler");
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_OPSELECTED as u8)
                        .u8(player)
                        .u64(65);
                });
                {
                    let clit = self.core.chains.current_chain.last_mut().expect("chained");
                    clit.triggering_effect = fe;
                    clit.evt = ch.evt.clone();
                }
                self.cards[handler.0 as usize]
                    .relate_effect
                    .insert((fe, chain_id));
                self.effect_dec_count(fe, player);
                if u64::from(self.effects[fe.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE == 0 {
                    self.effects[fe.0 as usize].kind |=
                        u16::try_from(c::EFFECT_TYPE_ACTIVATE).expect("fits");
                    self.core
                        .chains
                        .current_chain
                        .last_mut()
                        .expect("chained")
                        .flag |= CHAIN_ACTIVATING;
                }
                self.core.chains.select_chains.clear();
                self.core.selection.select_options.clear();
                let mut hint = crate::script::effect::EffectData::new(Some(handler), PLAYER_NONE);
                hint.kind = u16::try_from(c::EFFECT_TYPE_SINGLE).expect("fits");
                hint.code = 0;
                hint.flag[0] = eflag::CANNOT_DISABLE | 0x0400_0000;
                hint.description = 65;
                hint.reset_flag = c::RESET_CHAIN as u32;
                self.effects.push(hint);
                self.register_pushed_effect();
                let id = crate::ids::EffectId(
                    u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
                );
                self.card_add_effect(handler, id)
                    .expect("a chain hint effect is always registrable");
                Flow::Next
            }
            AddChainStep::Cost => {
                let clit = self
                    .core
                    .chains
                    .current_chain
                    .last()
                    .expect("chained")
                    .clone();
                let e = clit.triggering_effect;
                if self.effects[e.0 as usize].cost != 0 {
                    self.events.sub_solving_event.push(clit.evt.clone());
                    self.proc.emplace(Unit::ExecuteCost {
                        effect: e,
                        player: clit.triggering_player,
                    });
                }
                Flow::Next
            }
            AddChainStep::Target => {
                let clit = self
                    .core
                    .chains
                    .current_chain
                    .last()
                    .expect("chained")
                    .clone();
                let e = clit.triggering_effect;
                if self.effects[e.0 as usize].target != 0 {
                    self.events.sub_solving_event.push(clit.evt.clone());
                    self.proc.emplace(Unit::ExecuteTarget {
                        effect: e,
                        player: clit.triggering_player,
                    });
                }
                Flow::Next
            }
            AddChainStep::Announce => {
                self.break_effect(false);
                let clit = self
                    .core
                    .chains
                    .current_chain
                    .last()
                    .expect("chained")
                    .clone();
                let e = clit.triggering_effect;
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                if let Some(tg) = clit.target_cards {
                    let targets = self.groups[tg.0 as usize].container.clone();
                    if !targets.is_empty()
                        && self.effects[e.0 as usize].flag[0] & eflag::CARD_TARGET != 0
                    {
                        let player = clit.triggering_player;
                        for &card in &targets {
                            self.raise_single_event(
                                card,
                                None,
                                c::EVENT_BECOME_TARGET as u32,
                                Some(e),
                                0,
                                player,
                                0,
                                u32::from(clit.chain_count),
                            );
                        }
                        self.process_single_event();
                        let targets = self.groups[tg.0 as usize].container.clone();
                        if !targets.is_empty() {
                            self.raise_event_cards(
                                Some(targets),
                                c::EVENT_BECOME_TARGET as u32,
                                Some(e),
                                0,
                                player,
                                player,
                                u32::from(clit.chain_count),
                            );
                        }
                    }
                }
                let htype = u64::from(self.card_get_type(handler));
                let spell_trap = htype & (c::TYPE_SPELL | c::TYPE_TRAP) != 0;
                let lasting = htype
                    & (c::TYPE_CONTINUOUS
                        | c::TYPE_FIELD
                        | c::TYPE_EQUIP
                        | c::TYPE_PENDULUM
                        | c::TYPE_LINK)
                    != 0;
                if spell_trap
                    && lasting
                    && self.cards[handler.0 as usize]
                        .relate_effect
                        .contains(&(e, clit.chain_id))
                    && u64::from(self.cards[handler.0 as usize].location) == c::LOCATION_SZONE
                    && self.effects[e.0 as usize].flag[0] & eflag::FIELD_ONLY == 0
                {
                    self.core
                        .chains
                        .current_chain
                        .last_mut()
                        .expect("chained")
                        .flag |= CHAIN_CONTINUOUS_CARD;
                }
                if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0 {
                    if !self.core.chains.leave_confirmed.contains(&handler) {
                        self.core.chains.leave_confirmed.push(handler);
                    }
                    if !lasting
                        && self
                            .card_is_affected_by_effect(handler, c::EFFECT_REMAIN_FIELD as u32)
                            .is_none()
                    {
                        self.cards[handler.0 as usize].status |= c::STATUS_LEAVE_CONFIRMED as u32;
                    }
                }
                self.core.phase_action = true;
                let plain = clit.opinfos.get(&0x200).is_none_or(|o| o.op_count == 0)
                    || !(self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD)
                        || self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE));
                self.require(
                    plain,
                    "special summon counters of the old oath rulings are not ported yet",
                );
                let count = clit.chain_count;
                emit!(self, |w| {
                    w.u8(c::MSG_CHAINED as u8).u8(count);
                });
                let player = clit.triggering_player;
                self.raise_event(
                    Some(handler),
                    c::EVENT_CHAINING as u32,
                    Some(e),
                    0,
                    player,
                    player,
                    u32::from(count),
                );
                self.process_instant_event();
                self.core.chains.just_sent_cards.clear();
                self.core.chains.real_chain_count += 1;
                if !self.core.chains.new_chains.is_empty() {
                    self.proc.emplace(Unit::AddChain);
                }
                self.adjust_all();
                Flow::Done
            }
            AddChainStep::Continuous => {
                self.core.chains.is_activated_effect = true;
                let e = self.core.chains.new_chains[0].triggering_effect;
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                let (location, controller, htype, status) = {
                    let k = &self.cards[handler.0 as usize];
                    (
                        u64::from(k.location),
                        k.controller.expect("in a zone").id(),
                        u64::from(k.data.card_type),
                        k.status,
                    )
                };
                let quick = htype & c::TYPE_QUICKPLAY != 0
                    || self
                        .card_is_affected_by_effect(handler, c::EFFECT_BECOME_QUICK as u32)
                        .is_some();
                let set_turn = status & c::STATUS_SET_TURN as u32 != 0;
                let mut ecode = 0;
                if location == c::LOCATION_HAND {
                    if htype & c::TYPE_TRAP != 0 {
                        ecode = c::EFFECT_TRAP_ACT_IN_HAND;
                    } else if htype & c::TYPE_SPELL != 0
                        && quick
                        && self.infos.turn_player.id() != controller
                    {
                        ecode = c::EFFECT_QP_ACT_IN_NTPHAND;
                    }
                } else if location == c::LOCATION_SZONE {
                    if htype & c::TYPE_TRAP != 0 && set_turn {
                        ecode = c::EFFECT_TRAP_ACT_IN_SET_TURN;
                    }
                    if htype & c::TYPE_SPELL != 0 && quick && set_turn {
                        ecode = c::EFFECT_QP_ACT_IN_SET_TURN;
                    }
                }
                if ecode == 0 {
                    return Flow::goto(AddChainStep::Check);
                }
                // the out-of-place activation allowances: the ones with a function value or a count limit are offered (and spent) one at a time
                self.core.selection.select_effects_opt.clear();
                self.core.selection.select_options.clear();
                let eset = self.card_filter_effect(handler, ecode as u32, true);
                let mut has_no_side_effect_effs = false;
                if !eset.is_empty() {
                    for peff in eset {
                        let flag = self.effects[peff.0 as usize].flag[0];
                        if flag & eflag::FUNC_VALUE != 0 || flag & eflag::COUNT_LIMIT != 0 {
                            if self.effect_check_count_limit(peff, controller) {
                                self.core.selection.select_effects_opt.push(Some(peff));
                                self.core
                                    .selection
                                    .select_options
                                    .push(self.effects[peff.0 as usize].description);
                            }
                        } else {
                            has_no_side_effect_effs = true;
                        }
                    }
                    if self.core.selection.select_options.is_empty() {
                        return Flow::goto(AddChainStep::Check);
                    }
                    if has_no_side_effect_effs {
                        self.core.selection.select_options.insert(0, 99);
                        self.core.selection.select_effects_opt.insert(0, None);
                    }
                    if self.core.selection.select_options.len() == 1 {
                        self.set_returns_i32(0);
                    } else {
                        self.proc.emplace(Unit::SelectOption {
                            player: crate::types::Player::from_id(controller).expect("a player"),
                        });
                    }
                }
                Flow::Next
            }
            AddChainStep::Loop => {
                let e = self.core.chains.new_chains[0].triggering_effect;
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                if !self.core.selection.select_effects_opt.is_empty() {
                    let controller = self.cards[handler.0 as usize]
                        .controller
                        .expect("in a zone")
                        .id();
                    let pick = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                    if let Some(Some(eff)) =
                        self.core.selection.select_effects_opt.get(pick).copied()
                    {
                        self.effect_dec_count(eff, controller);
                        self.effect_get_value_args(
                            eff,
                            &[
                                crate::effects::CArg::Effect(Some(e)),
                                crate::effects::CArg::Card(handler),
                            ],
                        );
                    }
                }
                Flow::goto(AddChainStep::Check)
            }
            AddChainStep::Finish => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::SolveChain&)`, for chain links that are neither
    /// negated nor disabled, with no counters, oaths, delayed continuous effects or summon
    /// bookkeeping.
    pub(crate) fn solve_chain(
        &mut self,
        skip_trigger: bool,
        skip_freechain: bool,
        skip_new: bool,
        state: SolveChainStep,
    ) -> Flow {
        if self.core.chains.current_chain.is_empty() && state == SolveChainStep::Begin {
            return Flow::Done;
        }
        let Some(cait) = self.core.chains.current_chain.last().cloned() else {
            return self.solve_chain_tail(skip_trigger, skip_freechain, skip_new, state);
        };
        let e = cait.triggering_effect;
        match state {
            SolveChainStep::Begin => {
                emit!(self, |w| {
                    w.u8(c::MSG_CHAIN_SOLVING as u8).u8(cait.chain_count);
                });
                if let Some(h) = self.effect_get_handler(e) {
                    self.add_to_disable_check_list(h);
                }
                self.adjust_instant();
                let player = cait.triggering_player;
                self.raise_event(
                    None,
                    c::EVENT_CHAIN_ACTIVATING as u32,
                    Some(e),
                    0,
                    player,
                    player,
                    u32::from(cait.chain_count),
                );
                self.process_instant_event();
                Flow::Next
            }
            SolveChainStep::Disable => {
                if cait.flag & CHAIN_DISABLE_ACTIVATE != 0
                    && self.is_chain_negatable(cait.chain_count)
                {
                    self.remove_oath_effect(e);
                    let (flag, count_flag, count_code, hopt) = {
                        let d = &self.effects[e.0 as usize];
                        (d.flag[0], d.count_flag, d.count_code, d.count_hopt_index)
                    };
                    if flag & eflag::COUNT_LIMIT != 0
                        && u64::from(count_flag) & c::EFFECT_COUNT_CODE_OATH != 0
                    {
                        self.dec_effect_code(count_code, count_flag, hopt, cait.triggering_player);
                    }
                    if let Some(counters) = self
                        .core
                        .chains
                        .current_chain
                        .last_mut()
                        .and_then(|ch| ch.applied_chain_counters.take())
                    {
                        self.restore_chain_counter(cait.triggering_player, &counters);
                    }
                    let chaincount = u32::from(cait.chain_count);
                    let chaining = c::EVENT_CHAINING as u32;
                    self.core.triggers.new_fchain.retain(|ch| {
                        !(ch.evt.event_code == chaining && ch.evt.event_value == chaincount)
                    });
                    self.core.triggers.new_ochain.retain(|ch| {
                        !(ch.evt.event_code == chaining && ch.evt.event_value == chaincount)
                    });
                    let player = cait.triggering_player;
                    self.raise_event(
                        None,
                        c::EVENT_CHAIN_NEGATED as u32,
                        Some(e),
                        0,
                        player,
                        player,
                        chaincount,
                    );
                    self.process_instant_event();
                    return Flow::goto(SolveChainStep::Solved);
                }
                self.core
                    .chains
                    .current_chain
                    .last_mut()
                    .expect("solving a chain")
                    .applied_chain_counters = None;
                self.release_oath_relation(e);
                self.break_effect(true);
                self.core.chains.chain_solving = true;
                let player = cait.triggering_player;
                self.raise_event(
                    None,
                    c::EVENT_CHAIN_SOLVING as u32,
                    Some(e),
                    0,
                    player,
                    player,
                    u32::from(cait.chain_count),
                );
                self.process_instant_event();
                Flow::Next
            }
            SolveChainStep::Handler => {
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                let related = self.cards[handler.0 as usize]
                    .relate_effect
                    .contains(&(e, cait.chain_id));
                if cait.flag & CHAIN_CONTINUOUS_CARD != 0 && !related {
                    return Flow::goto(SolveChainStep::Cleanup);
                }
                if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0
                    && related
                    && cait.replace_op == 0
                {
                    self.card_enable_field_effect(handler, true);
                    if self.field.is_flag(c::DUEL_1_FACEUP_FIELD)
                        && u64::from(self.cards[handler.0 as usize].data.card_type) & c::TYPE_FIELD
                            != 0
                    {
                        let controller = self.cards[handler.0 as usize]
                            .controller
                            .expect("a chained card has a controller");
                        let fscard = self.field.players[usize::from(1 - controller.id())].szone[5];
                        if let Some(fscard) = fscard.filter(|f| {
                            self.cards[f.0 as usize].position & c::POS_FACEUP as u32 != 0
                        }) {
                            self.card_enable_field_effect(fscard, false);
                        }
                    }
                    self.adjust_instant();
                }
                // creating a continuous target must run even when the link is disabled
                let continuous_target =
                    self.effects[e.0 as usize].flag[0] & eflag::CONTINUOUS_TARGET != 0
                        && cait.replace_op == 0;
                if self.is_chain_disablable(cait.chain_count) && !continuous_target {
                    let status_disabled = u64::from(self.cards[handler.0 as usize].status)
                        & (c::STATUS_DISABLED | c::STATUS_FORBIDDEN)
                        != 0
                        && related;
                    if self.is_chain_disabled(cait.chain_count) || status_disabled {
                        if cait.flag & CHAIN_DISABLE_EFFECT == 0 {
                            emit!(self, |w| {
                                w.u8(c::MSG_CHAIN_DISABLED as u8).u8(cait.chain_count);
                            });
                        }
                        let player = cait.triggering_player;
                        self.raise_event(
                            None,
                            c::EVENT_CHAIN_DISABLED as u32,
                            Some(e),
                            0,
                            player,
                            player,
                            u32::from(cait.chain_count),
                        );
                        self.process_instant_event();
                        return Flow::goto(SolveChainStep::Cleanup);
                    }
                }
                Flow::Next
            }
            SolveChainStep::Operate => {
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                if cait.flag & CHAIN_CONTINUOUS_CARD != 0
                    && !self.cards[handler.0 as usize]
                        .relate_effect
                        .contains(&(e, cait.chain_id))
                {
                    return Flow::Next;
                }
                if cait.replace_op != 0 {
                    let backup = std::mem::replace(
                        &mut self.effects[e.0 as usize].operation,
                        cait.replace_op,
                    );
                    self.core
                        .chains
                        .current_chain
                        .last_mut()
                        .expect("solving a chain")
                        .backed_up_operation = backup;
                }
                if self.effects[e.0 as usize].operation != 0 {
                    self.events.sub_solving_event.push(cait.evt.clone());
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: e,
                        player: cait.triggering_player,
                    });
                }
                Flow::Next
            }
            SolveChainStep::Cleanup => {
                // `core.summoning.special_summoning.clear(); core.summoning.equiping_cards.clear();`
                self.core.summoning.equiping_cards.clear();
                if cait.backed_up_operation != 0 {
                    let replaced = std::mem::replace(
                        &mut self.effects[e.0 as usize].operation,
                        cait.backed_up_operation,
                    );
                    if replaced != 0 {
                        self.with_lua(|lua| lua.release_function(replaced));
                    }
                }
                let plain = cait.backed_up_operation != 0
                    || cait.opinfos.get(&0x200).is_none_or(|o| o.op_count == 0)
                    || !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD);
                self.require(
                    plain,
                    "special summon counters of the old oath rulings are not ported yet",
                );
                Flow::Next
            }
            SolveChainStep::Finish => {
                self.core.chains.chain_solving = false;
                self.core.no_candidate_sent = None;
                // continuous effects with `EFFECT_FLAG_DELAY` that were queued while the chain link was resolving run now
                let tp = self.infos.turn_player.id();
                if !self.core.chains.delayed_continuous_tp.is_empty() {
                    self.core.chains.conti_player = tp;
                    let ch = self.core.chains.delayed_continuous_tp.remove(0);
                    self.core.chains.sub_solving_continuous.push(ch);
                    self.proc.emplace(Unit::SolveContinuous {
                        reason_effect: None,
                        reason_player: 0,
                    });
                } else if !self.core.chains.delayed_continuous_ntp.is_empty() {
                    self.core.chains.conti_player = 1 - tp;
                    let ch = self.core.chains.delayed_continuous_ntp.remove(0);
                    self.core.chains.sub_solving_continuous.push(ch);
                    self.proc.emplace(Unit::SolveContinuous {
                        reason_effect: None,
                        reason_player: 0,
                    });
                } else {
                    self.core.chains.conti_player = PLAYER_NONE;
                }
                let player = cait.triggering_player;
                self.raise_event(
                    None,
                    c::EVENT_CHAIN_SOLVED as u32,
                    Some(e),
                    0,
                    player,
                    player,
                    u32::from(cait.chain_count),
                );
                self.adjust_disable_check_list();
                self.process_instant_event();
                Flow::goto(SolveChainStep::Solved)
            }
            SolveChainStep::Solved => {
                emit!(self, |w| {
                    w.u8(c::MSG_CHAIN_SOLVED as u8).u8(cait.chain_count);
                });
                let handler = self
                    .effect_get_handler(e)
                    .expect("a chained effect has a handler");
                let kind = u64::from(self.effects[e.0 as usize].kind);
                if kind & c::EFFECT_TYPE_ACTIVATE != 0 && cait.flag & CHAIN_ACTIVATING != 0 {
                    self.effects[e.0 as usize].kind &= !(c::EFFECT_TYPE_ACTIVATE as u16);
                }
                let k = &self.cards[handler.0 as usize];
                if cait.flag & CHAIN_HAND_EFFECT != 0
                    && k.position & c::POS_FACEUP as u32 == 0
                    && u64::from(k.location) == c::LOCATION_HAND
                {
                    let owner = k.controller.expect("in hand");
                    self.shuffle_hand(owner);
                }
                if let Some(tg) = cait.target_cards {
                    for card in self.groups[tg.0 as usize].container.clone() {
                        self.cards[card.0 as usize]
                            .relate_effect
                            .remove(&(e, cait.chain_id));
                    }
                }
                if u64::from(self.cards[handler.0 as usize].data.card_type) & c::TYPE_EQUIP != 0
                    && u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0
                    && self.cards[handler.0 as usize].equiping_target.is_none()
                    && self.cards[handler.0 as usize]
                        .relate_effect
                        .contains(&(e, cait.chain_id))
                {
                    self.cards[handler.0 as usize].status |= c::STATUS_LEAVE_CONFIRMED as u32;
                }
                if self.field.is_flag(c::DUEL_1_FACEUP_FIELD) {
                    let k = &self.cards[handler.0 as usize];
                    if u64::from(k.data.card_type) & c::TYPE_FIELD != 0
                        && u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0
                        && k.status & c::STATUS_LEAVE_CONFIRMED as u32 == 0
                        && k.relate_effect.contains(&(e, cait.chain_id))
                    {
                        let controller =
                            k.controller.expect("a chained card has a controller").id();
                        let fscard = self.field.players[usize::from(1 - controller)].szone[5];
                        if let Some(fscard) = fscard.filter(|f| {
                            self.cards[f.0 as usize].position & c::POS_FACEUP as u32 != 0
                        }) {
                            self.destroy_cards(
                                vec![fscard],
                                None,
                                c::REASON_RULE as u32,
                                1 - controller,
                                0,
                            );
                        }
                    }
                }
                self.effects[e.0 as usize].active_type = 0;
                self.effects[e.0 as usize].active_handler = None;
                self.cards[handler.0 as usize]
                    .relate_effect
                    .remove(&(e, cait.chain_id));
                for card in std::mem::take(&mut self.core.triggers.delayed_enable_set) {
                    if u64::from(self.cards[card.0 as usize].location) == c::LOCATION_MZONE {
                        self.card_enable_field_effect(card, true);
                    }
                }
                self.adjust_all();
                self.core.chains.current_chain.pop();
                self.core.chains.real_chain_count = (self.core.chains.real_chain_count - 1).max(0);
                if self.core.chains.current_chain.is_empty() {
                    self.clear_chain_limit();
                    return Flow::Next;
                }
                self.release_reserved_summon();
                Flow::Restart
            }
            _ => self.solve_chain_tail(skip_trigger, skip_freechain, skip_new, state),
        }
    }

    /// `if (core.summoning.summoning_card && core.reserved) subunits.push_back(reserved); core.summoning.summoning_card = nullptr`:
    /// a Summon or Set an effect asked for runs once the chain link that asked for it has resolved.
    fn release_reserved_summon(&mut self) {
        self.release_reserved(false);
    }

    /// `if ((core.summoning.summoning_card || core.battle.effect_damage_step == 1) && core.reserved) subunits.push_back(reserved)`; the
    /// damage-step condition only applies at the chain end (`SolveChain` step 12).
    fn release_reserved(&mut self, chain_end: bool) {
        if self.core.summoning.summoning_card.is_some()
            || self.core.summoning.summoning_proc_group_type != 0
            || (chain_end && self.core.battle.effect_damage_step == 1)
        {
            if let Some(unit) = self.core.reserved.take() {
                let step = std::mem::take(&mut self.core.reserved_step);
                self.proc.emplace_at(unit, step);
            }
        }
        self.core.summoning.summoning_card = None;
        self.core.summoning.summoning_proc_group_type = 0;
    }

    /// Steps 11 to 13 of `SolveChain`: confirmed leavers, chain end, and the point event.
    fn solve_chain_tail(
        &mut self,
        skip_trigger: bool,
        skip_freechain: bool,
        skip_new: bool,
        state: SolveChainStep,
    ) -> Flow {
        match state {
            SolveChainStep::LeaveConfirm => {
                let cards = &self.cards;
                self.core.chains.leave_confirmed.retain(|id| {
                    cards[id.0 as usize].status & c::STATUS_LEAVE_CONFIRMED as u32 != 0
                });
                if !self.core.chains.leave_confirmed.is_empty() {
                    let leaving = self.core.chains.leave_confirmed.clone();
                    self.send_to_grave(leaving, c::REASON_RULE as u32, None, None);
                }
                Flow::Next
            }
            SolveChainStep::Events => {
                let moved = std::mem::take(&mut self.events.point_event);
                self.events.used_event.extend(moved);
                emit!(self, |w| {
                    w.u8(c::MSG_CHAIN_END as u8);
                });
                self.reset_chain();
                self.release_reserved(true);
                Flow::Next
            }
            SolveChainStep::ChainEnd => {
                self.core.chains.just_sent_cards.clear();
                self.raise_event(None, c::EVENT_CHAIN_END as u32, None, 0, 0, 0, 0);
                self.process_instant_event();
                self.adjust_all();
                if !skip_trigger || !skip_new {
                    self.core.hint_timing[0] |= crate::processor::timing::CHAIN_END;
                    self.core.hint_timing[1] |= crate::processor::timing::CHAIN_END;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger,
                        skip_freechain: skip_freechain || skip_new,
                        skip_new,
                    });
                }
                self.set_returns_i32(1);
                Flow::Done
            }
            _ => Flow::Done,
        }
    }
}
