//! The Battle Step: attack declaration, the Damage Step and battle damage.
//!
//! Upstream: `Processors::BattleCommand`, `SelectBattleCmd`, `Damage`, `Destroy` (battle part)
//! and `Adjust`'s win check, effect-free. The six-step Battle Step and the single-chain Damage
//! Step flags are not ported.

use super::{emit, timing, Flow, Frame, Unit};
use crate::api::{Duel, Host};
use crate::card::CardId;
use crate::field::{GRAVE, MZONE};
use crate::types::constants as c;
use crate::types::Player;
use crate::wire::Writer;

impl<H: Host> Duel<H> {
    fn hint_event(&mut self, code: u64) {
        for p in 0..2u8 {
            emit(&mut self.out, |w| {
                w.u8(c::MSG_HINT as u8).u8(c::HINT_EVENT as u8).u8(p).u64(code);
            });
        }
    }

    fn atk(&self, id: CardId) -> u32 {
        u32::try_from(self.cards[id.0 as usize].data.attack).unwrap_or(0)
    }

    fn def(&self, id: CardId) -> u32 {
        let card = &self.cards[id.0 as usize];
        if u64::from(card.data.card_type) & c::TYPE_LINK != 0 {
            return 0;
        }
        u32::try_from(card.data.defense).unwrap_or(0)
    }

    /// Upstream: `field::adjust_all`; only the win check is observable without effects.
    pub(crate) fn adjust_all(&mut self) {
        self.infos.event_id += 1;
        self.core.readjust_map.clear();
        self.proc.emplace(Unit::Adjust);
    }

    /// Upstream: `field::adjust_instant`; the disable and self-destroy checks need effects that
    /// are not modelled.
    pub(crate) fn adjust_instant(&mut self) {
        self.infos.event_id += 1;
    }

    /// The win check shared by `Adjust` step 1 and `break_effect`.
    pub(crate) fn win_check(&mut self) {
        let (lp0, lp1) = (self.field.players[0].lp, self.field.players[1].lp);
        let [od0, od1] = self.core.overdraw;
        let nl_lp = [
            !self.filter_player_effect(0, c::EFFECT_CANNOT_LOSE_LP).is_empty(),
            !self.filter_player_effect(1, c::EFFECT_CANNOT_LOSE_LP).is_empty(),
        ];
        let nl_deck = [
            !self.filter_player_effect(0, c::EFFECT_CANNOT_LOSE_DECK).is_empty(),
            !self.filter_player_effect(1, c::EFFECT_CANNOT_LOSE_DECK).is_empty(),
        ];
        let (mut winp, mut rea) = (5u8, 1u8);
        if lp0 <= 0 && lp1 > 0 && !nl_lp[0] {
            (winp, rea) = (1, 1);
        }
        if od0 && !od1 && !nl_deck[0] {
            (winp, rea) = (1, 2);
        }
        if lp1 <= 0 && lp0 > 0 && !nl_lp[1] {
            (winp, rea) = (0, 1);
        }
        if od1 && !od0 && !nl_deck[1] {
            (winp, rea) = (0, 2);
        }
        if lp0 <= 0 && lp1 <= 0 && !(nl_lp[0] && nl_lp[1]) {
            winp = if nl_lp[0] { 0 } else if nl_lp[1] { 1 } else { 2 };
            rea = 1;
        }
        if od0 && od1 && !(nl_deck[0] && nl_deck[1]) {
            winp = if nl_deck[0] { 0 } else if nl_deck[1] { 1 } else { 2 };
            rea = 2;
        }
        if winp != 5 {
            emit(&mut self.out, |w| {
                w.u8(c::MSG_WIN as u8).u8(winp).u8(rea);
            });
            self.core.overdraw = [false; 2];
            self.core.win_player = 5;
            self.core.win_reason = 0;
        } else if self.core.win_player != 5 {
            let (wp, wr) = (self.core.win_player, self.core.win_reason);
            emit(&mut self.out, |w| {
                w.u8(c::MSG_WIN as u8).u8(wp).u8(wr as u8);
            });
            self.core.win_player = 5;
            self.core.win_reason = 0;
            self.core.overdraw = [false; 2];
        }
    }

    /// Upstream: `field::process(Processors::Adjust&)`, step 1.
    pub(super) fn adjust_unit(&mut self, step: u16) -> Flow {
        if step == 0 {
            self.core.re_adjust = false;
            return Flow::Next;
        }
        if step == 1 {
            self.win_check();
            self.control_adjust();
            return Flow::Next;
        }
        if step == 2 {
            // equip check: an equip card whose target no longer satisfies its equip limit is destroyed
            let tp = usize::from(self.infos.turn_player.id());
            let mut destroy_set = Vec::new();
            for p in [tp, 1 - tp] {
                for i in 0..5 {
                    let Some(id) = self.field.players[p].szone[i] else { continue };
                    if let Some(t) = self.cards[id.0 as usize].equiping_target {
                        if self.card_is_affected_by_effect_for(id, c::EFFECT_EQUIP_LIMIT as u32, t).is_none() {
                            destroy_set.push(id);
                        }
                    }
                }
            }
            if !destroy_set.is_empty() {
                self.core.re_adjust = true;
                self.destroy_cards(destroy_set, None, c::REASON_RULE as u32, crate::chain::PLAYER_NONE, 0);
            }
            return Flow::Next;
        }
        // step 12: hand cards are face-down unless public; a face-up card that is not public
        // asks for a shuffle of that hand
        for p in 0..2usize {
            let hand = self.field.players[p].hand.clone();
            for id in hand {
                let public = self.card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32).is_some();
                if !public && self.cards[id.0 as usize].position & c::POS_FACEUP as u32 != 0 {
                    self.core.shuffle_hand_check[p] = true;
                }
                self.cards[id.0 as usize].position = if public { c::POS_FACEUP as u32 } else { c::POS_FACEDOWN as u32 };
            }
        }
        let tp = usize::from(self.infos.turn_player.id());
        for p in [tp, 1 - tp] {
            if self.core.shuffle_hand_check[p] {
                self.shuffle_hand(crate::types::Player::from_id(p as u8).expect("a player index"));
            }
        }
        self.adjust_attack_cancel();
        if self.core.re_adjust {
            return Flow::Restart;
        }
        Flow::Done
    }

    /// Upstream: `Adjust` step 14, "attack cancel". Only the conditions that need no unported state:
    /// the attacker (or its target) left the Monster Zone, or the attacker is in Defense Position
    /// during the damage step. The field-id, control and attack-rollback conditions need the
    /// attack-replay state (`pre_field`, `attack_controler`, `opp_mzone`), which is not ported.
    fn adjust_attack_cancel(&mut self) {
        let Some(attacker) = self.core.attacker else { return };
        let unstoppable = self.card_is_affected_by_effect(attacker, c::EFFECT_UNSTOPPABLE_ATTACK as u32).is_some();
        if !unstoppable && self.cards[attacker.0 as usize].status & c::STATUS_ATTACK_CANCELED as u32 != 0 {
            return;
        }
        let in_damage = self.infos.phase == c::PHASE_DAMAGE as u32 || self.infos.phase == c::PHASE_DAMAGE_CAL as u32;
        let k = &self.cards[attacker.0 as usize];
        let left = k.location != MZONE;
        if !in_damage {
            if left {
                self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
            }
            return;
        }
        let defense = k.position & c::POS_DEFENSE as u32 != 0 && self.card_is_affected_by_effect(attacker, c::EFFECT_DEFENSE_ATTACK as u32).is_none();
        let target_left = self.core.attack_target.is_some_and(|t| self.cards[t.0 as usize].location != MZONE);
        if left || defense || target_left {
            self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
        }
    }

    /// Upstream: `field::process(Processors::Damage&)`, effect-free.
    pub(super) fn damage_unit(&mut self, player: Player, amount: u32, step: u16) -> Flow {
        match step {
            0 => {
                self.returns = amount.to_le_bytes().to_vec();
                if amount == 0 {
                    return Flow::Done;
                }
                Flow::Next
            }
            _ => {
                let p = usize::from(player.id());
                self.core.hint_timing[p] |= timing::DAMAGE;
                self.field.players[p].lp = self.field.players[p].lp.wrapping_sub(amount as i32);
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_DAMAGE as u8).u8(player.id()).u32(amount);
                });
                // upstream raises EVENT_DAMAGE with the reason card (the attacker) and then
                // EVENT_PRE/BATTLE_DAMAGE, which no admitted effect can listen to yet
                let attacker = self.core.attacker;
                let rp = attacker.and_then(|a| self.cards[a.0 as usize].controller).map_or(crate::chain::PLAYER_NONE, |pl| pl.id());
                self.raise_event(attacker, c::EVENT_DAMAGE as u32, None, c::REASON_BATTLE as u32, rp, player.id(), amount);
                self.process_instant_event();
                self.returns = amount.to_le_bytes().to_vec();
                Flow::Done
            }
        }
    }

    /// Upstream: `field::destroy(card_set, reason_effect, reason, reason_player, PLAYER_NONE, destination, 0)`
    /// for destinations the port supports (the Graveyard).
    pub(crate) fn destroy_cards(&mut self, mut targets: Vec<CardId>, reason_effect: Option<crate::ids::EffectId>, reason: u32, reason_player: u8, destination: u16) {
        assert!(u64::from(destination) & (c::LOCATION_HAND | c::LOCATION_DECK | c::LOCATION_REMOVED) == 0, "destroying to the hand, deck or banished zone is not ported yet");
        targets.sort_unstable();
        targets.dedup();
        // `destroy_canceled` is always empty here, so a card that is already being destroyed is dropped
        targets.retain(|&id| self.cards[id.0 as usize].status & c::STATUS_DESTROY_CONFIRMED as u32 == 0);
        for &id in &targets {
            let card = &mut self.cards[id.0 as usize];
            card.temp_reason.0 = card.reason;
            card.reason = reason;
            if u64::from(reason_player) != c::PLAYER_SELFDES {
                card.temp_reason.1 = card.reason_effect;
                card.temp_reason.2 = card.reason_player;
                if reason_effect.is_some() {
                    card.reason_effect = reason_effect;
                }
                card.reason_player = Player::from_id(reason_player);
            }
            card.status |= c::STATUS_DESTROY_CONFIRMED as u32;
            card.sendto = super::cards::SendToParam { player: Some(card.owner), position: c::POS_FACEUP as u32, location: GRAVE, sequence: 0 };
        }
        self.proc.emplace(Unit::Destroy { targets, reason_effect, reason, reason_player });
    }

    /// Upstream: `field::process(Processors::Destroy&)` without destruction-related effects
    /// (indestructible, substitute and replacement lookups find nothing: the processor admits no
    /// effect that could answer them). Steps 10 to 12 (the battle variant) are not used: the
    /// battle code enters at step 3 with the cards prepared.
    pub(super) fn destroy_unit(&mut self, targets: &mut Vec<CardId>, reason_effect: Option<crate::ids::EffectId>, reason: u32, reason_player: u8, step: u16) -> Flow {
        let rp = reason_player;
        match step {
            0 => {
                let mut kept = Vec::with_capacity(targets.len());
                for &id in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    let destructable = u64::from(card.location) & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) == 0;
                    if destructable {
                        kept.push(id);
                    } else {
                        let card = &mut self.cards[id.0 as usize];
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                        card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                    }
                }
                *targets = kept;
                Flow::Next
            }
            1 => {
                // `DestroyReplace` per card: one that already left the field is dropped
                let mut kept = Vec::with_capacity(targets.len());
                for &id in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    if u64::from(card.location) & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) != 0 {
                        let card = &mut self.cards[id.0 as usize];
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                        card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                    } else {
                        kept.push(id);
                    }
                }
                *targets = kept;
                Flow::Next
            }
            2 => Flow::Next,
            3 => {
                if targets.is_empty() {
                    self.set_returns_i32(0);
                    self.core.operated_set.clear();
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
                    let control = card.controller.expect("on the field or in hand");
                    let (e, r, p) = (card.reason_effect, card.reason, card.reason_player.map_or(crate::chain::PLAYER_NONE, Player::id));
                    self.core.hint_timing[usize::from(control.id())] |= timing::DESTROY;
                    self.raise_single_event(id, None, c::EVENT_DESTROY as u32, e, r, p, 0, 0);
                    kept.push(id);
                }
                kept.sort_unstable();
                *targets = kept;
                self.adjust_instant();
                self.process_single_event();
                self.raise_event_cards(Some(targets.clone()), c::EVENT_DESTROY as u32, reason_effect, reason, rp, 0, 0);
                self.process_instant_event();
                Flow::Next
            }
            4 => {
                for &id in targets.iter() {
                    let card = &mut self.cards[id.0 as usize];
                    card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                    if card.sendto.location == 0 {
                        card.sendto.location = GRAVE;
                    }
                }
                // `operation_replace(EFFECT_SEND_REPLACE)` finds nothing; the send enters at step 1
                let unit = Unit::send_to(targets.clone(), reason_effect, reason | c::REASON_DESTROY as u32, Player::from_id(rp));
                self.proc.subunits.push(Frame { unit, step: 1 });
                Flow::Next
            }
            _ => {
                self.core.operated_set = targets.iter().copied().filter(|&id| self.cards[id.0 as usize].reason & c::REASON_REPLACE as u32 == 0).collect();
                self.set_returns_i32(i32::try_from(self.core.operated_set.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::BattleCommand&)`.
    pub(super) fn battle_command(&mut self, phase_to_change_to: &mut u32, step: u16) -> Flow {
        let tp = self.infos.turn_player;
        let ti = usize::from(tp.id());
        assert!(
            !self.field.is_flag(c::DUEL_6_STEP_BATLLE_STEP) && !self.field.is_flag(c::DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP),
            "the six-step Battle Step and single-chain Damage Step are not ported"
        );
        match step {
            0 => {
                self.core.attacker = None;
                self.core.attack_target = None;
                self.core.select_chains.clear();
                self.core.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                {
                    let fe = &self.field.effects;
                    assert!(fe.continuous.range(c::EVENT_FREE_CHAIN as u32).is_empty(), "free-chain continuous effects are not ported yet");
                }
                // `activate` effects are Normal Spells (speed 1): only quick effects are listed
                let nil_event = self.core.nil_event.clone();
                let quick: Vec<crate::ids::EffectId> = self.field.effects.quick_o.range(c::EVENT_FREE_CHAIN as u32);
                for e in quick {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5]) {
                        self.core.select_chains.push(crate::chain::Chain::new(e));
                    }
                }
                let mzone: Vec<CardId> = self.field.players[ti].mzone.iter().flatten().copied().collect();
                // face-up attack position monsters that have not announced an attack yet
                self.core.attackable = mzone
                    .into_iter()
                    .filter(|&id| {
                        let card = &self.cards[id.0 as usize];
                        card.position == c::POS_FACEUP_ATTACK as u32 && card.announce_count == 0
                    })
                    .collect();
                self.core.to_m2 = !self.field.is_flag(c::DUEL_NO_MAIN_PHASE_2);
                self.core.to_ep = true;
                self.core.attack_cancelable = true;
                self.core.attack_cost_paid = 0;
                self.proc.emplace(Unit::SelectBattleCmd { player: tp });
                Flow::Next
            }
            1 => {
                let choice = self.returns_i32();
                let ctype = choice & 0xffff;
                if ctype == 1 {
                    let sel = ((choice as u32) >> 16) as usize;
                    let attacker = self.core.attackable[sel];
                    self.core.attacker = Some(attacker);
                    self.cards[attacker.0 as usize].status &= !(c::STATUS_ATTACK_CANCELED as u32);
                    return Flow::Jump(2);
                }
                if ctype == 0 {
                    let sel = ((choice as u32) >> 16) as usize;
                    let mut chain = self.core.select_chains.remove(sel);
                    let e = chain.triggering_effect;
                    assert!(u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_CONTINUOUS == 0, "continuous effects in the battle list are not ported yet");
                    let handler = self.handler_of(e);
                    chain.flag = 0;
                    chain.chain_id = u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                    chain.evt = crate::chain::TEvent { event_code: self.effects[e.0 as usize].code, event_player: crate::chain::PLAYER_NONE, reason_player: crate::chain::PLAYER_NONE, ..Default::default() };
                    self.chain_set_triggering_state(&mut chain, handler);
                    chain.triggering_player = tp.id();
                    self.core.new_chains.push(chain);
                    self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                    self.effect_dec_count(e, tp.id());
                    self.core.select_chains.clear();
                    self.proc.emplace(Unit::AddChain);
                    self.proc.emplace(Unit::QuickEffect { skip_freechain: false, priority_player: tp.opponent(), is_opponent: false });
                    self.core.priorities = [false; 2];
                    return Flow::Next;
                }
                *phase_to_change_to = ctype as u32;
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_EVENT as u8).u8(tp.opponent().id()).u64(29);
                });
                self.core.select_chains.clear();
                self.core.hint_timing[ti] = timing::BATTLE_STEP_END;
                self.proc.emplace(Unit::QuickEffect { skip_freechain: false, priority_player: tp.opponent(), is_opponent: false });
                self.core.priorities[ti] = true;
                self.core.priorities[usize::from(tp.opponent().id())] = false;
                Flow::Jump(39)
            }
            2 => {
                // the chain started by a battle-command activation resolves, then the command window restarts
                self.clear_chain_limit();
                let chained: Vec<CardId> = self.core.current_chain.iter().filter_map(|ch| self.effects[ch.triggering_effect.0 as usize].handler).collect();
                for h in chained {
                    self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                }
                self.proc.emplace(Unit::SolveChain { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Restart
            }
            // 3: no attack cost and the attack is not canceled
            4 => {
                self.return_cards = super::cards::ReturnCards::default();
                let targets: Vec<CardId> = self.field.players[usize::from(tp.opponent().id())].mzone.iter().flatten().copied().collect();
                if targets.is_empty() {
                    self.set_returns_i32(-2); // direct attack
                    return Flow::Jump(5);
                }
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(tp.id()).u64(549);
                });
                self.core.select_cards = targets;
                let cancelable = self.core.attack_cancelable;
                self.proc.emplace(Unit::SelectCard { player: tp, cancelable, min: 1, max: 1 });
                Flow::Jump(5)
            }
            6 => {
                if self.return_cards.canceled {
                    return Flow::Restart;
                }
                self.core.attack_target = if self.returns_i32() == -2 { None } else { Some(self.return_cards.list[0]) };
                Flow::Next
            }
            7 => {
                self.core.phase_action = true;
                self.core.activity[self.infos.turn_player as usize][super::ACT_ATTACK] += 1;
                let attacker = self.core.attacker.expect("an attacker is selected");
                self.check_card_counter(attacker, 5, self.infos.turn_player as u8);
                self.cards[attacker.0 as usize].attack_announce_count += 1;
                Flow::Next
            }
            8 => {
                self.core.attack_cancelable = true;
                let attacker = self.core.attacker.expect("attacking");
                let (cards, target) = (&self.cards, self.core.attack_target);
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_ATTACK as u8);
                    cards[attacker.0 as usize].write_info_location(w);
                    write_location_or_none(w, cards, target);
                });
                if let Some(t) = self.core.attack_target {
                    self.raise_single_event(t, None, c::EVENT_BE_BATTLE_TARGET as u32, None, 0, 0, tp.opponent().id(), 0);
                    self.raise_event(Some(t), c::EVENT_BE_BATTLE_TARGET as u32, None, 0, 0, tp.opponent().id(), 0);
                }
                self.raise_single_event(attacker, None, c::EVENT_ATTACK_ANNOUNCE as u32, None, 0, 0, tp.id(), 0);
                self.raise_event(Some(attacker), c::EVENT_ATTACK_ANNOUNCE as u32, None, 0, 0, tp.id(), 0);
                self.core.pre_field[0] = self.cards[attacker.0 as usize].fieldid_r;
                self.process_single_event();
                self.process_instant_event();
                self.core.hint_timing[ti] = timing::ATTACK;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Next
            }
            9 => {
                let attacker = self.core.attacker.expect("attacking");
                if !self.filter_player_effect(tp.id(), c::EFFECT_SKIP_BP).is_empty() || self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED != 0 {
                    return Flow::Jump(9);
                }
                self.hint_event(24);
                self.core.hint_timing = [timing::BATTLE_PHASE; 2];
                self.proc.subunits.push(Frame { unit: Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false }, step: 30 });
                Flow::Next
            }
            10 => {
                if self.returns_i32() != 0 {
                    return Flow::Jump(8);
                }
                self.adjust_all();
                Flow::Next
            }
            11 => {
                let attacker = self.core.attacker.expect("attacking");
                if self.card_is_affected_by_effect(attacker, c::EFFECT_ATTACK_DISABLED as u32).is_some() {
                    self.card_reset(attacker, c::EFFECT_ATTACK_DISABLED as u32, c::RESET_CODE as u32);
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_ATTACK_DISABLED as u8);
                    });
                    self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                }
                if !self.filter_player_effect(tp.id(), c::EFFECT_SKIP_BP).is_empty() || self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED != 0 {
                    return Flow::Jump(12);
                }
                // `core.attack_rollback` is only set by the opponent-field attack-cancel check, which is not ported
                self.cards[attacker.0 as usize].announce_count += 1;
                Flow::Jump(18)
            }
            13 => {
                let attacker = self.core.attacker.expect("attacking");
                let k = &self.cards[attacker.0 as usize];
                if k.fieldid_r == self.core.pre_field[0] && (!self.field.is_flag(c::DUEL_STORE_ATTACK_REPLAYS) || k.status as u64 & c::STATUS_ATTACK_CANCELED != 0) {
                    self.cards[attacker.0 as usize].announce_count += 1;
                }
                self.reset_phase(c::PHASE_DAMAGE as u32);
                self.adjust_all();
                Flow::Restart
            }
            19 => {
                self.infos.phase = c::PHASE_DAMAGE as u32;
                self.core.damage_calculated = false;
                let attacker = self.core.attacker.expect("attacking");
                let target = self.core.attack_target.map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                let k = &mut self.cards[attacker.0 as usize];
                k.attacked_count += 1;
                k.attacked_cards.add(target);
                self.core.battled_count[ti] += 1;
                self.adjust_all();
                Flow::Next
            }
            20 => {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_DAMAGE_STEP_START as u8);
                });
                self.hint_event(40);
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Next
            }
            21 => {
                if let Some(target) = self.core.attack_target {
                    let pos = self.cards[target.0 as usize].position;
                    if pos & c::POS_FACEDOWN as u32 != 0 {
                        self.change_position_one(target, pos >> 1, crate::chain::PLAYER_NONE, true);
                        self.adjust_all();
                    }
                }
                Flow::Next
            }
            22 => {
                self.hint_event(41);
                self.core.hint_timing[ti] = timing::DAMAGE_STEP;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Next
            }
            23 => {
                self.infos.phase = c::PHASE_DAMAGE_CAL as u32;
                self.adjust_all();
                Flow::Next
            }
            24 => {
                self.hint_event(42);
                self.core.hint_timing[ti] = timing::DAMAGE_CAL;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Next
            }
            26 => {
                self.damage_calculation();
                self.core.damage_calculated = true;
                Flow::Next
            }
            27 => {
                self.infos.phase = c::PHASE_DAMAGE as u32;
                self.core.hint_timing[ti] = 0;
                {
                    let attacker = self.core.attacker.expect("attacking");
                    let target = self.core.attack_target;
                    let fid_a = self.cards[attacker.0 as usize].fieldid_r;
                    let t = target.map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                    self.cards[attacker.0 as usize].battled_cards.add(t);
                    if let Some(t) = target {
                        self.cards[t.0 as usize].battled_cards.add(Some((attacker, fid_a)));
                    }
                }
                for p in 0..2u8 {
                    let amount = self.core.battle_damage[usize::from(p)];
                    if amount > 0 {
                        self.proc.emplace(Unit::Damage { player: Player::from_id(p).expect("0 or 1"), amount });
                    }
                }
                self.adjust_all();
                Flow::Next
            }
            28 => {
                // `battle_destroyed` was filled by the calculation; mark the cards to be destroyed
                let attacker = self.core.attacker.expect("attacking");
                let target = self.core.attack_target;
                let mut des = Vec::new();
                for (card_id, other) in [(Some(attacker), target), (target, Some(attacker))] {
                    let Some(id) = card_id else { continue };
                    let card = &self.cards[id.0 as usize];
                    if card.status as u64 & c::STATUS_BATTLE_RESULT == 0 || card.location != MZONE {
                        continue;
                    }
                    des.push(id);
                    let other_controller = other.and_then(|o| self.cards[o.0 as usize].controller);
                    let card = &mut self.cards[id.0 as usize];
                    card.reason_card = other;
                    card.reason = c::REASON_BATTLE as u32;
                    card.reason_player = other_controller;
                    card.sendto = super::cards::SendToParam { player: Some(card.owner), position: c::POS_FACEUP as u32, location: GRAVE, sequence: 0 };
                    card.status |= c::STATUS_DESTROY_CONFIRMED as u32;
                }
                for id in [Some(attacker), target].into_iter().flatten() {
                    self.cards[id.0 as usize].status &= !(c::STATUS_BATTLE_RESULT as u32);
                }
                self.core.battle_destroyed = des;
                Flow::Next
            }
            29 => {
                self.adjust_all();
                Flow::Next
            }
            30 => {
                for id in self.core.battle_destroyed.clone() {
                    let card = &mut self.cards[id.0 as usize];
                    card.status |= c::STATUS_BATTLE_DESTROYED as u32;
                    card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                }
                self.adjust_all();
                Flow::Next
            }
            31 => {
                // EVENT_BATTLED, then (step 32) the chain window after the damage calculation
                self.hint_event(43);
                self.core.hint_timing[0] |= timing::BATTLED;
                self.core.hint_timing[1] |= timing::BATTLED;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Jump(32)
            }
            33 => {
                let des: Vec<CardId> = std::mem::take(&mut self.core.battle_destroyed)
                    .into_iter()
                    .filter(|&id| self.cards[id.0 as usize].location == MZONE)
                    .collect();
                if !des.is_empty() {
                    self.proc.subunits.push(Frame { unit: Unit::Destroy { targets: des, reason_effect: None, reason: c::REASON_BATTLE as u32, reason_player: crate::chain::PLAYER_NONE }, step: 3 });
                }
                self.adjust_all();
                Flow::Next
            }
            34 => {
                self.core.damage_calculated = true;
                let attacker = self.core.attacker.expect("attacking");
                let target = self.core.attack_target;
                let destroyed = |s: &Self, id: CardId| {
                    let k = &s.cards[id.0 as usize];
                    k.status & c::STATUS_BATTLE_DESTROYED as u32 != 0 && u64::from(k.reason) & c::REASON_BATTLE != 0
                };
                let (mut ing, mut ed) = (Vec::new(), Vec::new());
                if let Some(t) = target.filter(|_| destroyed(self, attacker)) {
                    let r = self.cards[attacker.0 as usize].reason;
                    let tc = self.cards[t.0 as usize].controller.map_or(crate::chain::PLAYER_NONE, |p| p.id());
                    self.raise_single_event(t, None, c::EVENT_BATTLE_DESTROYING as u32, None, r, tc, 0, 1);
                    self.raise_single_event(attacker, None, c::EVENT_BATTLE_DESTROYED as u32, None, r, tc, 0, 0);
                    self.raise_single_event(attacker, None, c::EVENT_DESTROYED as u32, None, r, tc, 0, 0);
                    ing.push(t);
                    ed.push(attacker);
                }
                if let Some(t) = target.filter(|&t| destroyed(self, t)) {
                    let r = self.cards[t.0 as usize].reason;
                    let ac = self.cards[attacker.0 as usize].controller.map_or(crate::chain::PLAYER_NONE, |p| p.id());
                    self.raise_single_event(attacker, None, c::EVENT_BATTLE_DESTROYING as u32, None, r, ac, 0, 0);
                    self.raise_single_event(t, None, c::EVENT_BATTLE_DESTROYED as u32, None, r, ac, 0, 1);
                    self.raise_single_event(t, None, c::EVENT_DESTROYED as u32, None, r, ac, 0, 1);
                    ing.push(attacker);
                    ed.push(t);
                }
                if !ing.is_empty() {
                    self.raise_event_cards(Some(ing), c::EVENT_BATTLE_DESTROYING as u32, None, 0, 0, 0, 0);
                }
                if !ed.is_empty() {
                    self.raise_event_cards(Some(ed.clone()), c::EVENT_BATTLE_DESTROYED as u32, None, 0, 0, 0, 0);
                    self.raise_event_cards(Some(ed), c::EVENT_DESTROYED as u32, None, 0, 0, 0, 0);
                }
                self.raise_single_event(attacker, None, c::EVENT_DAMAGE_STEP_END as u32, None, 0, 0, 0, 0);
                if let Some(t) = target {
                    self.raise_single_event(t, None, c::EVENT_DAMAGE_STEP_END as u32, None, 0, 0, 0, 1);
                }
                self.raise_event_cards(None, c::EVENT_DAMAGE_STEP_END as u32, None, 0, 0, 0, 0);
                for id in [Some(attacker), target].into_iter().flatten() {
                    self.cards[id.0 as usize].status &= !(c::STATUS_BATTLE_DESTROYED as u32);
                }
                self.process_single_event();
                self.process_instant_event();
                self.hint_event(44);
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: true });
                Flow::Jump(38)
            }
            39 => {
                let attacker = self.core.attacker.expect("attacking");
                for id in [Some(attacker), self.core.attack_target].into_iter().flatten() {
                    let card = &mut self.cards[id.0 as usize];
                    card.status &= !(c::STATUS_OPPO_BATTLE as u32 | c::STATUS_BATTLE_DESTROYED as u32);
                }
                self.infos.phase = c::PHASE_BATTLE_STEP as u32;
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_DAMAGE_STEP_END as u8);
                });
                self.adjust_all();
                Flow::Restart
            }
            40 => {
                // no chain to resolve
                self.adjust_all();
                Flow::Next
            }
            41 => {
                self.infos.phase = c::PHASE_BATTLE as u32;
                self.proc.emplace(Unit::PhaseEvent { phase: c::PHASE_BATTLE as u32, is_opponent: false, priority_passed: false });
                self.adjust_all();
                Flow::Next
            }
            42 => {
                self.returns = [phase_to_change_to.to_le_bytes(), 0u32.to_le_bytes()].concat();
                Flow::Done
            }
            _ => Flow::Next,
        }
    }

    /// Upstream: `field::calculate_battle_damage` and `BattleCommand` step 26, effect-free:
    /// sets `core.battle_damage`, the `BATTLE_RESULT` statuses and announces `MSG_BATTLE`.
    fn damage_calculation(&mut self) {
        let attacker = self.core.attacker.expect("attacking");
        let target = self.core.attack_target;
        let pa = self.cards[attacker.0 as usize].controller.expect("on the field");
        let (aa, ad) = (self.atk(attacker), self.def(attacker));
        let (mut da, mut dd) = (0, 0);
        let mut damage = [0u32; 2];
        let mut destroyed = [false; 2];
        let a = aa; // the attacker is face-up in attack position
        if let Some(t) = target {
            da = self.atk(t);
            dd = self.def(t);
            let tcard = &self.cards[t.0 as usize];
            let pd = tcard.controller.expect("on the field");
            let attack_position = tcard.position & (c::POS_FACEUP_ATTACK | c::POS_FACEDOWN_ATTACK) as u32 != 0;
            let d = if attack_position { da } else { dd };
            let (ia, id) = (usize::from(pa.id()), usize::from(pd.id()));
            if attack_position {
                if a > d {
                    damage[id] = a - d;
                    destroyed[1] = true;
                } else if a < d {
                    damage[ia] = d - a;
                    destroyed[0] = true;
                } else if a != 0 || self.field.is_flag(c::DUEL_0_ATK_DESTROYED) {
                    destroyed = [true; 2];
                }
            } else if a > d {
                destroyed[1] = true;
            } else if a < d {
                damage[ia] = d - a;
            }
            if pa != pd {
                self.cards[attacker.0 as usize].status |= c::STATUS_OPPO_BATTLE as u32;
                self.cards[t.0 as usize].status |= c::STATUS_OPPO_BATTLE as u32;
            }
        } else if a != 0 {
            damage[usize::from(pa.opponent().id())] = a;
        }
        self.core.battle_damage = damage;
        for (i, id) in [Some(attacker), target].into_iter().enumerate() {
            if let Some(id) = id {
                let card = &mut self.cards[id.0 as usize];
                card.status &= !(c::STATUS_BATTLE_RESULT | c::STATUS_BATTLE_DESTROYED) as u32;
                if destroyed[i] {
                    card.status |= c::STATUS_BATTLE_RESULT as u32;
                }
            }
        }
        let cards = &self.cards;
        emit(&mut self.out, |w| {
            w.u8(c::MSG_BATTLE as u8);
            cards[attacker.0 as usize].write_info_location(w);
            w.u32(aa).u32(ad).u8(u8::from(destroyed[0]));
            write_location_or_none(w, cards, target);
            if target.is_some() {
                w.u32(da).u32(dd).u8(u8::from(destroyed[1]));
            } else {
                w.u32(0).u32(0).u8(0);
            }
        });
    }

    /// Upstream: `field::process(Processors::SelectBattleCmd&)`, effect-free.
    pub(super) fn select_battle_cmd(&mut self, player: Player, step: u16) -> Flow {
        if step != 0 {
            let choice = self.returns_i32();
            let (t, sel) = ((choice & 0xffff) as u32, ((choice as u32) >> 16) as usize);
            let invalid = t > 3
                || (t == 0 && sel >= self.core.select_chains.len())
                || (t == 1 && sel >= self.core.attackable.len())
                || (t == 2 && !self.core.to_m2)
                || (t == 3 && !self.core.to_ep);
            if invalid {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            return Flow::Done;
        }
        self.core.select_chains.sort_by_key(|ch| self.effects[ch.triggering_effect.0 as usize].id);
        let activations: Vec<(u32, u8, u8, u32, u64, u8)> = self
            .core
            .select_chains
            .iter()
            .map(|ch| {
                let d = &self.effects[ch.triggering_effect.0 as usize];
                let k = &self.cards[d.handler.expect("an activated effect has a handler").0 as usize];
                let mode = if d.flag[0] & crate::chain::eflag::FIELD_ONLY != 0 {
                    c::EFFECT_CLIENT_MODE_RESOLVE
                } else if u64::from(d.kind) & c::EFFECT_TYPE_ACTIONS == 0 {
                    c::EFFECT_CLIENT_MODE_RESET
                } else {
                    c::EFFECT_CLIENT_MODE_NORMAL
                };
                (k.data.code, k.controller.map_or(2, Player::id), k.location, k.sequence, d.description, mode as u8)
            })
            .collect();
        let attackers = self.core.attackable.clone();
        let (to_m2, to_ep) = (self.core.to_m2, self.core.to_ep);
        let opponent_monsters = self.field.players[usize::from(player.opponent().id())].mzone.iter().flatten().count();
        let cards = &self.cards;
        emit(&mut self.out, |w| {
            w.u8(c::MSG_SELECT_BATTLECMD as u8).u8(player.id());
            w.u32(activations.len() as u32);
            for &(code, controler, location, sequence, description, mode) in &activations {
                w.u32(code).u8(controler).u8(location).u32(sequence).u64(description).u8(mode);
            }
            w.u32(attackers.len() as u32);
            for &id in &attackers {
                let card = &cards[id.0 as usize];
                w.u32(card.data.code).u8(card.controller.map_or(2, Player::id)).u8(card.location).u8(card.sequence as u8);
                w.u8(u8::from(opponent_monsters == 0));
            }
            w.u8(u8::from(to_m2)).u8(u8::from(to_ep));
        });
        self.proc.awaiting = Some(player);
        Flow::Next
    }
}

fn write_location_or_none(w: &mut Writer, cards: &[crate::card::Card], id: Option<CardId>) {
    match id {
        Some(id) => cards[id.0 as usize].write_info_location(w),
        None => {
            w.u8(0).u8(0).u32(0).u32(0);
        }
    }
}
