//! The Battle Step: attack declaration, the Damage Step and battle damage.
//!
//! Upstream: `Processors::BattleCommand`, `SelectBattleCmd`, `Damage`, `Destroy` (battle part)
//! and `Adjust`'s win check, effect-free. The six-step Battle Step and the single-chain Damage
//! Step (`DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP`, the `skip_new` flag of the damage substep
//! windows) are ported.

use super::{
    timing, AdjustStep, BattleStep, DamageStepStep, Flow, ForcedBattleStep, Frame, PromptState,
    Stage, UniqueDestroyStep, Unit,
};
use crate::api::Duel;
use crate::card::CardId;
use crate::field::{GRAVE, MZONE};
use crate::ids::EffectId;
use crate::types::constants as c;
use crate::types::Player;
use crate::wire::Writer;

impl Duel {
    fn hint_event(&mut self, code: u64) {
        for p in 0..2u8 {
            emit!(self, |w| {
                w.u8(c::MSG_HINT as u8)
                    .u8(c::HINT_EVENT as u8)
                    .u8(p)
                    .u64(code);
            });
        }
    }

    fn atk(&mut self, id: CardId) -> u32 {
        self.card_get_attack(id).cast_unsigned()
    }

    fn def(&mut self, id: CardId) -> u32 {
        self.card_get_defense(id).cast_unsigned()
    }

    /// Upstream: `field::adjust_all`; only the win check is observable without effects.
    pub(crate) fn adjust_all(&mut self) {
        self.infos.event_id += 1;
        self.core.adjust.readjust_map.clear();
        self.proc.emplace(Unit::Adjust);
    }

    /// The end of the damage step's flip delay: the queued flip triggers go to the front of the pending chains.
    fn end_flip_delay(&mut self) {
        self.core.adjust.flip_delayed = false;
        let mut f = std::mem::take(&mut self.core.triggers.new_fchain_b);
        f.append(&mut self.core.triggers.new_fchain);
        self.core.triggers.new_fchain = f;
        let mut o = std::mem::take(&mut self.core.triggers.new_ochain_b);
        o.append(&mut self.core.triggers.new_ochain);
        self.core.triggers.new_ochain = o;
    }

    /// Upstream: `field::adjust_instant`; the disable and self-destroy checks need effects that
    /// are not modelled.
    pub(crate) fn adjust_instant(&mut self) {
        self.infos.event_id += 1;
        self.adjust_disable_check_list();
        self.adjust_self_destroy_set();
    }

    /// Upstream: `field::adjust_self_destroy_set`, for `EFFECT_SELF_DESTROY` (`SetUniqueOnField` cards and
    /// `EFFECT_SELF_TOGRAVE` cannot be on the field yet).
    pub(crate) fn adjust_self_destroy_set(&mut self) {
        if self.core.adjust.selfdes_disabled
            || !self.core.adjust.self_destroy_set.is_empty()
            || !self.core.adjust.self_tograve_set.is_empty()
            || !self.core.adjust.unique_destroy_set.is_empty()
        {
            return;
        }
        let mut p = usize::from(self.infos.turn_player.id());
        for _ in 0..2 {
            let mut uniq_set = Vec::new();
            let ucards: Vec<CardId> = self.core.adjust.unique_cards[p].iter().copied().collect();
            for u in ucards {
                let k = &self.cards[u.0 as usize];
                let blocked = (c::STATUS_DISABLED | c::STATUS_FORBIDDEN) as u32;
                if k.position & c::POS_FACEUP as u32 == 0
                    || k.status & c::STATUS_EFFECT_ENABLED as u32 == 0
                    || k.status & blocked != 0
                {
                    continue;
                }
                let cset = self.card_get_unique_target(u, p as u8, None);
                match cset.as_slice() {
                    [] => self.cards[u.0 as usize].unique_fieldid = 0,
                    [one] => {
                        self.cards[u.0 as usize].unique_fieldid = self.cards[one.0 as usize].fieldid
                    }
                    _ => uniq_set.push(u),
                }
            }
            uniq_set.sort_by_key(|&u| self.cards[u.0 as usize].fieldid);
            for u in uniq_set {
                self.proc.emplace(Unit::SelfDestroyUnique {
                    unique_card: u,
                    playerid: p as u8,
                });
                self.core.adjust.unique_destroy_set.insert(u);
            }
            p = 1 - p;
        }
        let mut cset = Vec::new();
        let mut cset_all = Vec::new();
        for p in 0..2 {
            let pf = &self.field.players[p];
            let ids: Vec<CardId> = pf
                .mzone
                .iter()
                .chain(pf.szone.iter())
                .flatten()
                .copied()
                .collect();
            cset.extend(ids);
        }
        for id in cset {
            let k = &self.cards[id.0 as usize];
            let in_mzone = k.location == MZONE;
            if k.position & c::POS_FACEUP as u32 == 0
                || (in_mzone && k.status & c::STATUS_BATTLE_DESTROYED as u32 != 0)
            {
                continue;
            }
            cset_all.push(id);
            if self
                .card_is_affected_by_effect(id, c::EFFECT_SELF_DESTROY as u32)
                .is_some()
                && !self.substitute_pending(id)
            {
                self.core.adjust.self_destroy_set.insert(id);
            }
        }
        if self.core.adjust.self_tograve_flag {
            for id in cset_all {
                if self
                    .card_is_affected_by_effect(id, c::EFFECT_SELF_TOGRAVE as u32)
                    .is_some()
                {
                    self.core.adjust.self_tograve_set.insert(id);
                }
            }
        }
        if !self.core.adjust.self_destroy_set.is_empty() {
            self.proc.emplace(Unit::SelfDestroy);
        }
        if !self.core.adjust.self_tograve_set.is_empty() {
            self.proc.emplace(Unit::SelfToGrave);
        }
    }

    /// Whether a card equipped to `card` is being destroyed in its place. Until that card has left the field it would
    /// protect `card` again, so queueing the self-destruction now would nest without end.
    fn substitute_pending(&self, card: CardId) -> bool {
        self.cards[card.0 as usize].equiping_cards.iter().any(|&q| {
            let k = &self.cards[q.0 as usize];
            k.replace_destroy_fieldid == Some(k.fieldid)
                && !k
                    .effects
                    .equip
                    .range(c::EFFECT_DESTROY_SUBSTITUTE as u32)
                    .is_empty()
        })
    }

    /// Upstream: `card::get_unique_target`.
    pub(crate) fn card_get_unique_target(
        &mut self,
        ucard: CardId,
        controler: u8,
        icard: Option<CardId>,
    ) -> Vec<CardId> {
        let (upos, uloc) = (
            self.cards[ucard.0 as usize].unique_pos,
            u64::from(self.cards[ucard.0 as usize].unique_location),
        );
        let mut out = std::collections::BTreeSet::new();
        for p in 0..2u8 {
            if upos[usize::from(p)] == 0 {
                continue;
            }
            let pf = &self.field.players[usize::from(controler ^ p)];
            let mut cands: Vec<(CardId, bool)> = Vec::new();
            if uloc & c::LOCATION_MZONE != 0 {
                cands.extend(pf.mzone.iter().flatten().map(|&x| (x, true)));
            }
            if uloc & c::LOCATION_SZONE != 0 {
                cands.extend(pf.szone.iter().flatten().map(|&x| (x, false)));
            }
            for (x, mz) in cands {
                let k = &self.cards[x.0 as usize];
                if Some(x) != icard
                    && k.position & c::POS_FACEUP as u32 != 0
                    && !(mz && k.status & c::STATUS_SPSUMMON_STEP as u32 != 0)
                    && self.card_check_unique_code(ucard, x)
                {
                    out.insert(x);
                }
            }
        }
        out.into_iter().collect()
    }

    /// Upstream: `field::process(Processors::SelfDestroyUnique&)`.
    pub(super) fn self_destroy_unique_unit(
        &mut self,
        unique_card: CardId,
        playerid: &mut u8,
        state: UniqueDestroyStep,
    ) -> Flow {
        match state {
            UniqueDestroyStep::Check => {
                if !self.core.adjust.unique_cards[usize::from(*playerid)].contains(&unique_card) {
                    self.core.adjust.unique_destroy_set.remove(&unique_card);
                    return Flow::Done;
                }
                let cset = self.card_get_unique_target(unique_card, *playerid, None);
                match cset.as_slice() {
                    [] => self.cards[unique_card.0 as usize].unique_fieldid = 0,
                    [one] => {
                        self.cards[unique_card.0 as usize].unique_fieldid =
                            self.cards[one.0 as usize].fieldid
                    }
                    _ => {
                        let mut select = Vec::new();
                        for attempt in 0..4 {
                            let want_flagged = attempt < 2;
                            select = cset
                                .iter()
                                .copied()
                                .filter(|&x| {
                                    let k = &self.cards[x.0 as usize];
                                    k.controller.is_some_and(|p| p.id() == *playerid)
                                        && (!want_flagged || k.unique_fieldid != u32::MAX)
                                })
                                .collect();
                            if !select.is_empty() {
                                break;
                            }
                            *playerid = 1 - *playerid;
                        }
                        self.core.selection.select_cards.clone_from(&select);
                        if let [only] = select.as_slice() {
                            self.return_cards.list = vec![*only];
                        } else {
                            let pid = *playerid;
                            emit!(self, |w| {
                                w.u8(c::MSG_HINT as u8)
                                    .u8(c::HINT_SELECTMSG as u8)
                                    .u8(pid)
                                    .u64(534);
                            });
                            self.proc.emplace(Unit::SelectCard {
                                player: Player::from_id(pid).expect("a player"),
                                cancelable: false,
                                min: 1,
                                max: 1,
                            });
                        }
                        return Flow::Next;
                    }
                }
                self.core.adjust.unique_destroy_set.remove(&unique_card);
                Flow::Done
            }
            UniqueDestroyStep::Select => {
                let cset = self.card_get_unique_target(unique_card, *playerid, None);
                let mcard = self.return_cards.list[0];
                self.cards[unique_card.0 as usize].unique_fieldid =
                    self.cards[mcard.0 as usize].fieldid;
                let (effect, controller) = (
                    self.cards[unique_card.0 as usize].unique_effect,
                    self.cards[unique_card.0 as usize].controller,
                );
                let others: Vec<CardId> = cset.into_iter().filter(|&x| x != mcard).collect();
                for &x in &others {
                    let k = &mut self.cards[x.0 as usize];
                    k.temp_reason.1 = k.reason_effect;
                    k.temp_reason.2 = k.reason_player;
                    k.reason_effect = effect;
                    k.reason_player = controller.map_or(crate::chain::PLAYER_NONE, Player::id);
                }
                self.destroy_cards(
                    others,
                    None,
                    c::REASON_RULE as u32,
                    c::PLAYER_SELFDES as u8,
                    0,
                );
                Flow::Next
            }
            UniqueDestroyStep::Finish => {
                self.core.adjust.unique_destroy_set.remove(&unique_card);
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SelfToGrave&)`.
    pub(super) fn self_to_grave_unit(&mut self, stage: Stage) -> Flow {
        match stage {
            Stage::Run => {
                let Some(id) = self.core.adjust.self_tograve_set.pop_first() else {
                    return Flow::Next;
                };
                if let Some(e) = self.card_is_affected_by_effect(id, c::EFFECT_SELF_TOGRAVE as u32)
                {
                    let hp = self.effect_handler_player(e);
                    let k = &mut self.cards[id.0 as usize];
                    k.temp_reason.1 = k.reason_effect;
                    k.temp_reason.2 = k.reason_player;
                    k.reason_effect = Some(e);
                    k.reason_player = hp;
                    self.send_to_cards(
                        vec![id],
                        None,
                        c::REASON_EFFECT as u32,
                        None,
                        None,
                        GRAVE,
                        0,
                        c::POS_FACEUP as u32,
                        false,
                    );
                }
                Flow::Restart
            }
            Stage::Settle => {
                self.set_returns_i32(0);
                self.core.selection.operated_set.clear();
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SelfDestroy&)`.
    pub(super) fn self_destroy_unit(&mut self, stage: Stage) -> Flow {
        match stage {
            Stage::Run => {
                let Some(id) = self.core.adjust.self_destroy_set.pop_first() else {
                    return Flow::Next;
                };
                if let Some(e) = self.card_is_affected_by_effect(id, c::EFFECT_SELF_DESTROY as u32)
                {
                    let hp = self.effect_handler_player(e);
                    let k = &mut self.cards[id.0 as usize];
                    k.temp_reason.1 = k.reason_effect;
                    k.temp_reason.2 = k.reason_player;
                    k.reason_effect = Some(e);
                    k.reason_player = hp;
                    self.destroy_cards(
                        vec![id],
                        Some(e),
                        c::REASON_EFFECT as u32,
                        c::PLAYER_SELFDES as u8,
                        0,
                    );
                }
                Flow::Restart
            }
            Stage::Settle => {
                self.set_returns_i32(0);
                self.core.selection.operated_set.clear();
                Flow::Done
            }
        }
    }

    /// The win check shared by `Adjust` step 1 and `break_effect`.
    pub(crate) fn win_check(&mut self) {
        self.win_check_inner(false);
    }

    /// `adjust`: the `Adjust` form, which is skipped while the turn is being force-ended and handles relay duels.
    pub(crate) fn win_check_inner(&mut self, adjust: bool) {
        if adjust && self.core.battle.force_turn_end {
            return;
        }
        let (lp0, lp1) = (self.field.players[0].lp, self.field.players[1].lp);
        let [od0, od1] = self.core.adjust.overdraw;
        let nl_lp = [
            !self
                .filter_player_effect(0, c::EFFECT_CANNOT_LOSE_LP)
                .is_empty(),
            !self
                .filter_player_effect(1, c::EFFECT_CANNOT_LOSE_LP)
                .is_empty(),
        ];
        let nl_deck = [
            !self
                .filter_player_effect(0, c::EFFECT_CANNOT_LOSE_DECK)
                .is_empty(),
            !self
                .filter_player_effect(1, c::EFFECT_CANNOT_LOSE_DECK)
                .is_empty(),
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
            winp = if nl_lp[0] {
                0
            } else if nl_lp[1] {
                1
            } else {
                2
            };
            rea = 1;
        }
        if od0 && od1 && !(nl_deck[0] && nl_deck[1]) {
            winp = if nl_deck[0] {
                0
            } else if nl_deck[1] {
                1
            } else {
                2
            };
            rea = 2;
        }
        if adjust && self.field.is_flag(c::DUEL_RELAY) {
            if winp == 2 {
                let p1 = self.relay_check(0);
                let p2 = self.relay_check(1);
                if p1 && !p2 {
                    winp = 0;
                } else if !p1 && p2 {
                    winp = 1;
                } else if p1 && p2 {
                    winp = 5;
                    self.core.adjust.overdraw = [false; 2];
                }
            } else if winp < 2 && self.relay_check(1 - winp) {
                winp = 5;
                self.core.adjust.overdraw = [false; 2];
            }
        }
        if winp != 5 {
            emit!(self, |w| {
                w.u8(c::MSG_WIN as u8).u8(winp).u8(rea);
            });
            self.core.adjust.overdraw = [false; 2];
            self.core.adjust.win_player = 5;
            self.core.adjust.win_reason = 0;
        } else if self.core.adjust.win_player != 5 {
            let (wp, wr) = (self.core.adjust.win_player, self.core.adjust.win_reason);
            emit!(self, |w| {
                w.u8(c::MSG_WIN as u8).u8(wp).u8(wr as u8);
            });
            self.core.adjust.win_player = 5;
            self.core.adjust.win_reason = 0;
            self.core.adjust.overdraw = [false; 2];
        }
    }

    /// Upstream: `field::process(Processors::Adjust&)`, step 1.
    pub(super) fn adjust_unit(&mut self, state: AdjustStep) -> Flow {
        if state == AdjustStep::Begin {
            self.core.adjust.re_adjust = false;
            return Flow::Next;
        }
        if state == AdjustStep::Disable {
            self.win_check_inner(true);
            // upstream `Adjust` step 2: every monster and spell/trap is re-checked for disabling
            let tp = usize::from(self.infos.turn_player.id());
            for p in [tp, 1 - tp] {
                let all: Vec<CardId> = self.field.players[p]
                    .mzone
                    .iter()
                    .chain(self.field.players[p].szone.iter())
                    .flatten()
                    .copied()
                    .collect();
                for id in all {
                    self.add_to_disable_check_list(id);
                }
            }
            self.adjust_disable_check_list();
            self.proc.emplace(Unit::RefreshLoc {
                previously_disabled: 0,
                current: None,
                dis_count: 0,
                disfield: Vec::new(),
                extra_mzone: Vec::new(),
                extra_szone: Vec::new(),
            });
            return Flow::Next;
        }
        if state == AdjustStep::TrapMonsters {
            // upstream step 3: a Trap Monster under `EFFECT_DISABLE_TRAPMONSTER` goes back to the Spell/Trap Zone
            let mut sets: [Vec<CardId>; 2] = [Vec::new(), Vec::new()];
            for p in 0..2usize {
                let zone: Vec<CardId> = self.field.players[p]
                    .mzone
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                for card in zone {
                    if u64::from(self.card_get_type(card)) & c::TYPE_TRAPMONSTER != 0
                        && self
                            .card_is_affected_by_effect(card, c::EFFECT_DISABLE_TRAPMONSTER as u32)
                            .is_some()
                    {
                        sets[p].push(card);
                    }
                }
                sets[p].sort_unstable();
            }
            if !sets[0].is_empty() || !sets[1].is_empty() {
                self.core.adjust.re_adjust = true;
                self.core.adjust.trap_monster_adjust_set = sets;
                self.proc.emplace(Unit::TrapMonsterAdjust {
                    to_grave: Vec::new(),
                    oppo_selection: false,
                });
            }
            return Flow::Next;
        }
        if state == AdjustStep::Control {
            self.control_adjust();
            return Flow::Next;
        }
        if state == AdjustStep::Grant {
            self.remove_brainwashing_adjust();
            // upstream step 8: `EFFECT_TYPE_GRANT` effects give and take away their effects
            if self.adjust_grant_effect() {
                self.core.adjust.re_adjust = true;
            }
            return Flow::Next;
        }
        if state == AdjustStep::SelfDestroy {
            if !self.core.adjust.selfdes_disabled {
                self.adjust_self_destroy_set();
            }
            return Flow::Next;
        }
        if state == AdjustStep::EquipCheck {
            // equip check: an equip card whose target no longer satisfies its equip limit is destroyed
            let tp = usize::from(self.infos.turn_player.id());
            let mut destroy_set = Vec::new();
            for p in [tp, 1 - tp] {
                for i in 0..5 {
                    let Some(id) = self.field.players[p].szone[i] else {
                        continue;
                    };
                    if let Some(t) = self.cards[id.0 as usize].equiping_target {
                        if self
                            .card_is_affected_by_effect_for(id, c::EFFECT_EQUIP_LIMIT as u32, t)
                            .is_none()
                        {
                            destroy_set.push(id);
                        }
                    }
                }
            }
            if !destroy_set.is_empty() {
                self.core.adjust.re_adjust = true;
                self.destroy_cards(
                    destroy_set,
                    None,
                    c::REASON_RULE as u32,
                    crate::chain::PLAYER_NONE,
                    0,
                );
            }
            return Flow::Next;
        }
        if state == AdjustStep::Position {
            // upstream step 11: `EFFECT_SET_POSITION` forces a monster's battle position
            let mut tp = usize::from(self.infos.turn_player.id());
            let mut adjust: Vec<(CardId, u32)> = Vec::new();
            for _ in 0..2 {
                let row: Vec<CardId> = self.field.players[tp]
                    .mzone
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                for id in row {
                    let t = u64::from(self.cards[id.0 as usize].data.card_type);
                    if t & c::TYPE_LINK != 0 && t & c::TYPE_MONSTER != 0 {
                        continue;
                    }
                    if self
                        .card_is_affected_by_effect(id, c::EFFECT_CANNOT_CHANGE_POS_E as u32)
                        .is_some()
                    {
                        continue;
                    }
                    let eset = self.card_filter_effect(id, c::EFFECT_SET_POSITION as u32, true);
                    let Some(&last) = eset.last() else { continue };
                    let pos = self.effect_get_value(last, None, &[]) as u32;
                    let card = &mut self.cards[id.0 as usize];
                    if pos & 0xff != card.position {
                        adjust.push((id, pos));
                        card.status = if card.status & c::STATUS_JUST_POS as u32 != 0 {
                            card.status | c::STATUS_CONTINUOUS_POS as u32
                        } else {
                            card.status & !(c::STATUS_CONTINUOUS_POS as u32)
                        };
                    } else {
                        card.status &= !(c::STATUS_CONTINUOUS_POS as u32);
                    }
                    card.status &= !(c::STATUS_JUST_POS as u32);
                }
                tp = 1 - tp;
            }
            if !adjust.is_empty() {
                self.core.adjust.re_adjust = true;
                self.change_position_effect(adjust, None, crate::chain::PLAYER_NONE, true);
            }
            return Flow::Next;
        }
        // step 12: hand cards are face-down unless public; a face-up card that is not public
        // asks for a shuffle of that hand
        for p in 0..2usize {
            let hand = self.field.players[p].hand.clone();
            for id in hand {
                let public = self
                    .card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32)
                    .is_some();
                if !public && self.cards[id.0 as usize].position & c::POS_FACEUP as u32 != 0 {
                    self.core.adjust.shuffle_hand_check[p] = true;
                }
                self.cards[id.0 as usize].position = if public {
                    c::POS_FACEUP as u32
                } else {
                    c::POS_FACEDOWN as u32
                };
            }
        }
        let tp = usize::from(self.infos.turn_player.id());
        for p in [tp, 1 - tp] {
            if self.core.adjust.shuffle_hand_check[p] {
                self.shuffle_hand(crate::types::Player::from_id(p as u8).expect("a player index"));
            }
        }
        // upstream step 13: reverse deck
        if self.core.adjust.deck_reverse_check {
            let reversed = !self.filter_field_effect(c::EFFECT_REVERSE_DECK).is_empty();
            if std::mem::replace(&mut self.core.adjust.deck_reversed, reversed) != reversed {
                self.reverse_deck(0);
                self.reverse_deck(1);
                emit!(self, |w| {
                    w.u8(c::MSG_REVERSE_DECK as u8);
                });
                if reversed {
                    for p in 0..2u8 {
                        if let Some(&ptop) = self.field.players[usize::from(p)].main.last() {
                            self.emit_deck_top(p, 0, ptop);
                        }
                    }
                }
            }
        }
        self.adjust_attack_cancel();
        // upstream step 15
        self.raise_event(
            None,
            c::EVENT_ADJUST as u32,
            None,
            0,
            crate::chain::PLAYER_NONE,
            crate::chain::PLAYER_NONE,
            0,
        );
        self.process_instant_event();
        if self.core.adjust.re_adjust {
            return Flow::Restart;
        }
        Flow::Done
    }

    /// Upstream: `field::reverse_deck`: turns the order of a player's Deck around.
    pub(crate) fn reverse_deck(&mut self, player: u8) {
        let p = usize::from(player);
        self.field.players[p].main.reverse();
        self.field.reset_sequence(
            &mut self.cards,
            Player::from_id(player).expect("a player index"),
            crate::field::DECK,
        );
    }

    /// Upstream: `Adjust` step 14, "attack cancel".
    fn adjust_attack_cancel(&mut self) {
        let Some(attacker) = self.core.battle.attacker else {
            return;
        };
        let unstoppable = self
            .card_is_affected_by_effect(attacker, c::EFFECT_UNSTOPPABLE_ATTACK as u32)
            .is_some();
        if !unstoppable
            && self.cards[attacker.0 as usize].status & c::STATUS_ATTACK_CANCELED as u32 != 0
        {
            return;
        }
        let in_damage = self.infos.phase == c::PHASE_DAMAGE as u32
            || self.infos.phase == c::PHASE_DAMAGE_CAL as u32;
        if !in_damage {
            let capable = self.card_is_capable_attack(attacker);
            let k = &self.cards[attacker.0 as usize];
            if !capable
                || k.controller != k.attack_controler
                || k.fieldid_r != self.core.battle.pre_field[0]
            {
                self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                return;
            }
            if self.core.battle.attack_rollback {
                return;
            }
            let tp = self.infos.turn_player;
            let fidset: std::collections::BTreeSet<u32> = self.field.players
                [usize::from(tp.opponent().id())]
            .mzone
            .iter()
            .flatten()
            .map(|&id| self.cards[id.0 as usize].fieldid_r)
            .collect();
            if fidset != self.core.battle.opp_mzone || !self.confirm_attack_target() {
                self.core.battle.attack_rollback = true;
            }
            return;
        }
        let k = &self.cards[attacker.0 as usize];
        let defense = k.position & c::POS_DEFENSE as u32 != 0
            && self
                .card_is_affected_by_effect(attacker, c::EFFECT_DEFENSE_ATTACK as u32)
                .is_none();
        let k = &self.cards[attacker.0 as usize];
        let target_bad = self.core.battle.attack_target.is_some_and(|t| {
            let tk = &self.cards[t.0 as usize];
            tk.location != MZONE
                || tk.controller != tk.attack_controler
                || tk.fieldid_r != self.core.battle.pre_field[1]
        });
        if k.location != MZONE
            || k.fieldid_r != self.core.battle.pre_field[0]
            || defense
            || k.controller != k.attack_controler
            || target_bad
        {
            self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
        }
    }

    /// Upstream: `field::get_attack_target` (the attack-target restriction effects; `select_target` also applies
    /// the battle-target restrictions). Returns `(atype, targets)`: 1 `EFFECT_ONLY_BE_ATTACKED`, 2 `EFFECT_ONLY_ATTACK_MONSTER`,
    /// 3 `EFFECT_MUST_ATTACK_MONSTER`, 4 free choice. Sets `direct_attackable` and `core.battle.must_attack_map`.
    pub(crate) fn get_attack_target(
        &mut self,
        pcard: CardId,
        chain_attack: bool,
        select_target: bool,
    ) -> (u8, Vec<CardId>) {
        self.cards[pcard.0 as usize].direct_attackable = false;
        self.core.battle.must_attack_map.clear();
        let Some(p) = self.cards[pcard.0 as usize].controller else {
            return (4, Vec::new());
        };
        let opp: Vec<CardId> = self.field.players[usize::from(p.opponent().id())]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        let (mut auto_attack, mut only_attack, mut must_attack) =
            (Vec::new(), Vec::new(), Vec::new());
        for &t in &opp {
            if self
                .card_is_affected_by_effect(t, c::EFFECT_ONLY_BE_ATTACKED as u32)
                .is_some()
            {
                auto_attack.push(t);
            }
            if self
                .card_is_affected_by_effect_for(pcard, c::EFFECT_ONLY_ATTACK_MONSTER as u32, t)
                .is_some()
            {
                only_attack.push(t);
            }
            if let Some(e) =
                self.card_is_affected_by_effect_for(pcard, c::EFFECT_MUST_ATTACK_MONSTER as u32, t)
            {
                must_attack.push(t);
                self.core.battle.must_attack_map.push((e, t));
            }
        }
        let attacker = self.core.battle.attacker;
        let (atype, pv) = if !auto_attack.is_empty() {
            if auto_attack.len() != 1 {
                return (1, Vec::new());
            }
            (1, auto_attack)
        } else if self
            .card_is_affected_by_effect(pcard, c::EFFECT_ONLY_ATTACK_MONSTER as u32)
            .is_some()
        {
            if only_attack.len() != 1 {
                return (2, Vec::new());
            }
            (2, only_attack)
        } else if self
            .card_is_affected_by_effect(pcard, c::EFFECT_MUST_ATTACK_MONSTER as u32)
            .is_some()
        {
            if must_attack.is_empty() {
                return (3, Vec::new());
            }
            (3, must_attack)
        } else {
            let mut tg: Vec<CardId> = opp
                .iter()
                .copied()
                .filter(|&t| Some(t) != attacker)
                .collect();
            if !self
                .filter_player_effect(p.id(), c::EFFECT_SELF_ATTACK)
                .is_empty()
                && (self
                    .card_is_affected_by_effect(pcard, c::EFFECT_ATTACK_ALL as u32)
                    .is_none()
                    || tg.is_empty())
            {
                tg.extend(
                    self.field.players[usize::from(p.id())]
                        .mzone
                        .iter()
                        .flatten()
                        .copied()
                        .filter(|&t| Some(t) != attacker),
                );
            }
            (4, tg)
        };
        let mut extra_count = 0;
        for e in self.card_filter_effect(pcard, c::EFFECT_EXTRA_ATTACK as u32, false) {
            extra_count = extra_count.max(self.effect_get_value(e, Some(pcard), &[]) as i32);
        }
        let mut extra_count_m = 0;
        for e in self.card_filter_effect(pcard, c::EFFECT_EXTRA_ATTACK_MONSTER as u32, false) {
            extra_count_m = extra_count_m.max(self.effect_get_value(e, Some(pcard), &[]) as i32);
        }
        let mut v = Vec::new();
        let announce_count = self.cards[pcard.0 as usize].announce_count as i32;
        if !chain_attack
            && announce_count > extra_count
            && (extra_count_m == 0
                || announce_count > extra_count_m
                || self.cards[pcard.0 as usize].announced_cards.has_direct())
        {
            if let Some(e) = self
                .card_is_affected_by_effect(pcard, c::EFFECT_ATTACK_ALL as u32)
                .filter(|_| self.cards[pcard.0 as usize].attack_all_target)
            {
                for &t in &pv {
                    if !self.effect_check_value_condition(e, &[crate::effects::CArg::Card(t)]) {
                        continue;
                    }
                    let fid = self.cards[t.0 as usize].fieldid_r;
                    if i64::from(self.cards[pcard.0 as usize].announced_cards.find(fid))
                        >= self.effect_get_value(e, Some(t), &[])
                    {
                        continue;
                    }
                    if atype >= 2
                        && self
                            .card_is_affected_by_effect_for(
                                t,
                                c::EFFECT_IGNORE_BATTLE_TARGET as u32,
                                pcard,
                            )
                            .is_some()
                    {
                        continue;
                    }
                    if select_target
                        && (atype == 2 || atype == 4)
                        && self.battle_target_restricted(pcard, t)
                    {
                        continue;
                    }
                    v.push(t);
                }
            }
            return (atype, v);
        }
        // chain attack or the announce count check passed
        let mut mcount = 0;
        for &t in &pv {
            if atype >= 2
                && self
                    .card_is_affected_by_effect_for(t, c::EFFECT_IGNORE_BATTLE_TARGET as u32, pcard)
                    .is_some()
            {
                continue;
            }
            if self.cards[t.0 as usize].controller != Some(p) {
                mcount += 1;
            }
            if chain_attack
                && self
                    .core
                    .battle
                    .chain_attack_target
                    .is_some_and(|ct| ct != t)
            {
                continue;
            }
            if select_target
                && (atype == 2 || atype == 4)
                && self.battle_target_restricted(pcard, t)
            {
                continue;
            }
            v.push(t);
        }
        if atype <= 3 {
            return (atype, v);
        }
        if (mcount == 0
            || self
                .card_is_affected_by_effect(pcard, c::EFFECT_DIRECT_ATTACK as u32)
                .is_some()
            || self.core.battle.attack_player)
            && self
                .card_is_affected_by_effect(pcard, c::EFFECT_CANNOT_DIRECT_ATTACK as u32)
                .is_none()
            && !(!chain_attack && extra_count_m != 0 && announce_count > extra_count)
            && !(chain_attack && self.core.battle.chain_attack_target.is_some())
        {
            self.cards[pcard.0 as usize].direct_attackable = true;
        }
        (4, v)
    }

    fn battle_target_restricted(&mut self, attacker: CardId, target: CardId) -> bool {
        self.card_is_affected_by_effect_for(
            target,
            c::EFFECT_CANNOT_BE_BATTLE_TARGET as u32,
            attacker,
        )
        .is_some()
            || self
                .card_is_affected_by_effect_for(
                    attacker,
                    c::EFFECT_CANNOT_SELECT_BATTLE_TARGET as u32,
                    target,
                )
                .is_some()
    }

    /// Upstream: `field::attack_all_target_check` (update the validity for `EFFECT_ATTACK_ALL`).
    pub(crate) fn attack_all_target_check(&mut self) {
        let Some(attacker) = self.core.battle.attacker else {
            return;
        };
        let Some(target) = self.core.battle.attack_target else {
            self.cards[attacker.0 as usize].attack_all_target = false;
            return;
        };
        let Some(e) = self.card_is_affected_by_effect(attacker, c::EFFECT_ATTACK_ALL as u32) else {
            return;
        };
        if self.effect_get_value(e, Some(target), &[]) == 0 {
            self.cards[attacker.0 as usize].attack_all_target = false;
        }
    }

    /// Upstream: `card::check_cost_condition`: every cost effect's `cost` function, called with
    /// `(effect, card, player)`, must hold.
    pub(crate) fn check_cost_condition(&mut self, card: CardId, code: u32, player: u8) -> bool {
        let mut eset = self.filter_player_effect(player, u64::from(code));
        eset.extend(self.card_filter_effect(card, code, true));
        for e in eset {
            let f = self.effects[e.0 as usize].cost;
            if !self.check_condition_args(
                f,
                &[
                    crate::effects::CArg::Effect(Some(e)),
                    crate::effects::CArg::Card(card),
                    crate::effects::CArg::Int(i64::from(player)),
                ],
            ) {
                return false;
            }
        }
        true
    }

    /// Upstream: `card::is_capable_attack_announce`.
    pub(crate) fn card_is_capable_attack_announce(&mut self, card: CardId) -> bool {
        if !self.card_is_capable_attack(card) {
            return false;
        }
        if self
            .card_is_affected_by_effect(card, c::EFFECT_CANNOT_ATTACK_ANNOUNCE as u32)
            .is_some()
            && self
                .card_is_affected_by_effect(card, c::EFFECT_UNSTOPPABLE_ATTACK as u32)
                .is_none()
        {
            return false;
        }
        let tp = self.infos.turn_player.id();
        if !self.check_cost_condition(card, c::EFFECT_ATTACK_COST as u32, tp) {
            return false;
        }
        true
    }

    /// Upstream: `Duel.ChangeAttacker`.
    pub(crate) fn change_attacker(&mut self, new_attacker: CardId, ignore_count: bool) {
        let attacker = self
            .core
            .battle
            .attacker
            .expect("ChangeAttacker needs an attacker");
        if attacker == new_attacker {
            return;
        }
        let target = self
            .core
            .battle
            .attack_target
            .map(|t| (t, self.cards[t.0 as usize].fieldid_r));
        let k = &mut self.cards[attacker.0 as usize];
        k.announce_count += 1;
        k.announced_cards.add(target);
        self.attack_all_target_check();
        self.core.battle.attacker = Some(new_attacker);
        let k = &mut self.cards[new_attacker.0 as usize];
        k.attack_controler = k.controller;
        self.core.battle.pre_field[0] = self.cards[new_attacker.0 as usize].fieldid_r;
        if !ignore_count {
            let in_damage = self.infos.phase == c::PHASE_DAMAGE as u32;
            let k = &mut self.cards[new_attacker.0 as usize];
            k.attack_announce_count += 1;
            if in_damage {
                k.attacked_count += 1;
                k.attacked_cards.add(target);
            }
        }
    }

    /// Upstream: `Duel.ChainAttack`.
    pub(crate) fn start_chain_attack(&mut self, target: Option<CardId>, set_target: bool) {
        let Some(attacker) = self.core.battle.attacker else {
            return;
        };
        let re = self.core.reason_effect;
        if !self.card_is_affected_by(attacker, re) {
            return;
        }
        self.core.battle.chain_attack = true;
        self.core.battle.chain_attacker_id = self.cards[attacker.0 as usize].fieldid;
        if set_target {
            self.core.battle.chain_attack_target = target;
        }
    }

    /// Upstream: `Card.CanChainAttack`.
    pub(crate) fn card_can_chain_attack(
        &mut self,
        card: CardId,
        ac: u8,
        monsters_only: bool,
    ) -> bool {
        if self.core.battle.attacker != Some(card) {
            return false;
        }
        let tp = self.infos.turn_player;
        let k = &self.cards[card.0 as usize];
        if k.status as u64 & c::STATUS_BATTLE_DESTROYED != 0
            || k.controller != Some(tp)
            || k.fieldid_r != self.core.battle.pre_field[0]
        {
            return false;
        }
        if !self.card_is_capable_attack_announce(card) {
            return false;
        }
        let k = &self.cards[card.0 as usize];
        if (ac != 0 && k.announce_count >= u32::from(ac))
            || (ac == 2
                && self
                    .card_is_affected_by_effect(card, c::EFFECT_EXTRA_ATTACK as u32)
                    .is_some())
        {
            return false;
        }
        let (_, cv) = self.get_attack_target(card, true, true);
        self.core.selection.select_cards = cv.clone();
        !(cv.is_empty() && (monsters_only || !self.cards[card.0 as usize].direct_attackable))
    }

    /// Upstream: `Duel.ChangeAttackTarget`.
    pub(crate) fn change_attack_target(&mut self, target: Option<CardId>, ignore: bool) -> bool {
        let Some(attacker) = self.core.battle.attacker else {
            return false;
        };
        if !self.card_is_capable_attack(attacker)
            || self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED != 0
        {
            return false;
        }
        let (_, cv) = self.get_attack_target(attacker, self.core.battle.chain_attack, true);
        let ok = target.is_some_and(|t| cv.contains(&t))
            || ignore
            || (target.is_none()
                && self
                    .card_is_affected_by_effect(attacker, c::EFFECT_CANNOT_DIRECT_ATTACK as u32)
                    .is_none());
        if !ok {
            return false;
        }
        self.core.battle.attack_target = target;
        self.core.battle.attack_rollback = false;
        let turnp = self.infos.turn_player;
        self.core.battle.opp_mzone = self.field.players[usize::from(turnp.opponent().id())]
            .mzone
            .iter()
            .flatten()
            .map(|&id| self.cards[id.0 as usize].fieldid_r)
            .collect();
        // upstream queues the message first and fills in the target's location after the events; no
        // admitted effect can move a card in between
        {
            let (cards, a) = (&self.cards, attacker);
            emit!(self, |w| {
                w.u8(c::MSG_ATTACK as u8);
                cards[a.0 as usize].write_info_location(w);
                write_location_or_none(w, cards, target);
            });
        }
        match target {
            Some(t) => {
                let event_player = if self.cards[t.0 as usize].controller != Some(turnp) {
                    turnp.id()
                } else {
                    turnp.opponent().id()
                };
                self.raise_single_event(
                    t,
                    None,
                    c::EVENT_BE_BATTLE_TARGET as u32,
                    None,
                    c::REASON_REPLACE as u32,
                    0,
                    event_player,
                    0,
                );
                self.raise_event(
                    Some(t),
                    c::EVENT_BE_BATTLE_TARGET as u32,
                    None,
                    c::REASON_REPLACE as u32,
                    0,
                    event_player,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
            }
            None => self.core.battle.attack_player = true,
        }
        true
    }

    /// Upstream: `field::confirm_attack_target`.
    fn confirm_attack_target(&mut self) -> bool {
        let Some(attacker) = self.core.battle.attacker else {
            return false;
        };
        let (_, cv) = self.get_attack_target(attacker, self.core.battle.chain_attack, false);
        match self.core.battle.attack_target {
            Some(t) => cv.contains(&t),
            None => self.cards[attacker.0 as usize].direct_attackable,
        }
    }

    /// Upstream: `field::destroy(card_set, reason_effect, reason, reason_player, PLAYER_NONE, destination, 0)`
    /// (`playerid` is always `PLAYER_NONE`, so the owner receives the card).
    pub(crate) fn destroy_cards(
        &mut self,
        mut targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: u8,
        destination: u16,
    ) {
        let destination = if u64::from(destination)
            & (c::LOCATION_HAND | c::LOCATION_DECK | c::LOCATION_REMOVED)
            == 0
        {
            GRAVE
        } else {
            destination as u8
        };
        targets.sort_unstable();
        targets.dedup();
        // `destroy_canceled` is always empty here, so a card that is already being destroyed is dropped
        targets.retain(|&id| {
            self.cards[id.0 as usize].status & c::STATUS_DESTROY_CONFIRMED as u32 == 0
        });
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
                card.reason_player = reason_player;
            }
            card.status |= c::STATUS_DESTROY_CONFIRMED as u32;
            card.sendto = super::cards::SendToParam {
                player: Some(card.owner),
                position: c::POS_FACEUP as u32,
                location: destination,
                sequence: 0,
                check_cb: false,
            };
        }
        self.proc.emplace(Unit::Destroy {
            targets,
            group: None,
            reason_effect,
            reason,
            reason_player,
        });
    }

    /// Upstream: `field::process(Processors::DamageStep&)`.
    pub(super) fn damage_step(
        &mut self,
        attacker: &mut Option<CardId>,
        attack_target: &mut Option<CardId>,
        new_attack: bool,
        backup_phase: &mut u32,
        state: DamageStepStep,
    ) -> Flow {
        let tp = self.infos.turn_player;
        let ti = usize::from(tp.id());
        match state {
            DamageStepStep::Begin => {
                if self.core.battle.effect_damage_step != 0 && !new_attack {
                    return Flow::Done;
                }
                self.core.battle.effect_damage_step = 1;
                std::mem::swap(&mut self.core.battle.attacker, attacker);
                std::mem::swap(&mut self.core.battle.attack_target, attack_target);
                *backup_phase = self.infos.phase;
                let a = self.core.battle.attacker.expect("a damage-step attacker");
                let t = self.core.battle.attack_target;
                if self.cards[a.0 as usize].location != MZONE
                    || t.is_some_and(|t| self.cards[t.0 as usize].location != MZONE)
                {
                    return Flow::goto(DamageStepStep::Finish);
                }
                if new_attack {
                    self.core.counts.activity[ti][super::ACT_ATTACK] += 1;
                    self.core.battle.battled_count[ti] += 1;
                    self.check_card_counter(a, 5, tp.id());
                }
                let tup = t.map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                self.cards[a.0 as usize].announced_cards.add(tup);
                self.attack_all_target_check();
                let (cards, target) = (&self.cards, t);
                emit!(self, |w| {
                    w.u8(c::MSG_ATTACK as u8);
                    cards[a.0 as usize].write_info_location(w);
                    write_location_or_none(w, cards, target);
                });
                self.infos.phase = c::PHASE_DAMAGE as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_DAMAGE_STEP_START as u8);
                });
                self.core.battle.pre_field[0] = self.cards[a.0 as usize].fieldid_r;
                self.cards[a.0 as usize].attacked_count += 1;
                if let Some(t) = t {
                    self.core.battle.pre_field[1] = self.cards[t.0 as usize].fieldid_r;
                    let pos = self.cards[t.0 as usize].position;
                    if pos & c::POS_FACEDOWN as u32 != 0 {
                        self.change_position_one(t, pos >> 1, crate::chain::PLAYER_NONE, true);
                        self.adjust_all();
                    }
                } else {
                    self.core.battle.pre_field[1] = 0;
                }
                Flow::Next
            }
            DamageStepStep::Calc => {
                self.infos.phase = c::PHASE_DAMAGE_CAL as u32;
                self.proc.emplace_at(
                    Unit::BattleCommand {
                        phase_to_change_to: 0,
                        is_replaying_attack: false,
                        attack_announce_failed: false,
                        forced_attack: false,
                        forced_attack_done: false,
                        repeat_battle_phase: false,
                        second_battle_phase_is_optional: false,
                    },
                    26,
                );
                // the unit itself waits in `core.reserved` until the chain that asked for it has resolved
                self.core.reserved = Some(Unit::DamageStep {
                    attacker: *attacker,
                    attack_target: *attack_target,
                    new_attack,
                    backup_phase: *backup_phase,
                });
                self.core.reserved_step = 2;
                Flow::Done
            }
            DamageStepStep::Damage => {
                self.core.battle.effect_damage_step = 2;
                self.proc.emplace_at(
                    Unit::BattleCommand {
                        phase_to_change_to: 0,
                        is_replaying_attack: false,
                        attack_announce_failed: false,
                        forced_attack: false,
                        forced_attack_done: false,
                        repeat_battle_phase: false,
                        second_battle_phase_is_optional: false,
                    },
                    32,
                );
                Flow::Next
            }
            DamageStepStep::Finish => {
                std::mem::swap(&mut self.core.battle.attacker, attacker);
                std::mem::swap(&mut self.core.battle.attack_target, attack_target);
                for id in [self.core.battle.attacker, self.core.battle.attack_target]
                    .into_iter()
                    .flatten()
                {
                    self.cards[id.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                }
                self.core.battle.effect_damage_step = 0;
                self.infos.phase = *backup_phase;
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::ForcedBattle&)`.
    pub(super) fn forced_battle(
        &mut self,
        backup_phase: &mut u32,
        state: ForcedBattleStep,
    ) -> Flow {
        let tp = self.infos.turn_player;
        match state {
            ForcedBattleStep::Begin => {
                if !self
                    .filter_player_effect(tp.id(), c::EFFECT_CANNOT_BP)
                    .is_empty()
                {
                    return Flow::Done;
                }
                self.core.counts.activity[tp.id() as usize][super::ACT_BATTLE_PHASE] += 1;
                if !self
                    .filter_player_effect(tp.id(), c::EFFECT_SKIP_BP)
                    .is_empty()
                    || self.core.battle.force_turn_end
                {
                    emit!(self, |w| {
                        w.u8(c::MSG_NEW_PHASE as u8)
                            .u16(c::PHASE_BATTLE_START as u16);
                    });
                    self.reset_phase(c::PHASE_BATTLE_START as u32);
                    self.reset_phase(c::PHASE_BATTLE_STEP as u32);
                    self.reset_phase(c::PHASE_BATTLE as u32);
                    self.adjust_all();
                    let phase = self.infos.phase as u16;
                    emit!(self, |w| {
                        w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                    });
                    return Flow::Done;
                }
                *backup_phase = self.infos.phase;
                let attacker = self
                    .core
                    .battle
                    .forced_attacker
                    .expect("ForceAttack sets the attacker");
                let target = self.core.battle.forced_attack_target;
                if !self.card_is_capable_attack_announce(attacker) {
                    return Flow::Done;
                }
                let (_, cv) = self.get_attack_target(attacker, false, true);
                if (cv.is_empty() && !self.cards[attacker.0 as usize].direct_attackable)
                    || target.is_some_and(|t| !cv.contains(&t))
                {
                    return Flow::Done;
                }
                self.core.battle.attacker = Some(attacker);
                self.core.battle.attack_target = target;
                for p in 0..2 {
                    let on_field: Vec<CardId> = self.field.players[p]
                        .mzone
                        .iter()
                        .flatten()
                        .copied()
                        .collect();
                    for id in on_field {
                        let k = &mut self.cards[id.0 as usize];
                        k.attack_announce_count = 0;
                        k.announce_count = 0;
                        k.attacked_count = 0;
                        k.announced_cards.clear();
                        k.attacked_cards.clear();
                        k.battled_cards.clear();
                    }
                }
                self.core.battle.attack_cancelable = true;
                self.core.battle.attack_cost_paid = 0;
                self.core.battle.chain_attacker_id = 0;
                self.core.battle.chain_attack_target = None;
                self.set_returns_i32(1);
                self.reset_phase(self.infos.phase);
                self.reset_phase(c::PHASE_BATTLE_START as u32);
                self.infos.phase = c::PHASE_BATTLE_STEP as u32;
                self.clear_pending_triggers_pub();
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8)
                        .u16(c::PHASE_BATTLE_START as u16);
                });
                self.proc.emplace_at(
                    Unit::BattleCommand {
                        phase_to_change_to: 0,
                        is_replaying_attack: false,
                        attack_announce_failed: false,
                        forced_attack: true,
                        forced_attack_done: false,
                        repeat_battle_phase: false,
                        second_battle_phase_is_optional: false,
                    },
                    1,
                );
                Flow::Next
            }
            ForcedBattleStep::Finish => {
                self.reset_phase(self.infos.phase);
                self.infos.phase = *backup_phase;
                self.clear_pending_triggers_pub();
                for p in 0..2 {
                    let on_field: Vec<CardId> = self.field.players[p]
                        .mzone
                        .iter()
                        .flatten()
                        .copied()
                        .collect();
                    for id in on_field {
                        let k = &mut self.cards[id.0 as usize];
                        k.attack_announce_count = 0;
                        k.announce_count = 0;
                        k.attacked_count = 0;
                        k.announced_cards.clear();
                        k.attacked_cards.clear();
                        k.battled_cards.clear();
                    }
                }
                self.core.battle.attacker = None;
                self.core.battle.attack_target = None;
                let phase = self.infos.phase as u16;
                emit!(self, |w| {
                    w.u8(c::MSG_NEW_PHASE as u8).u16(phase);
                });
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::BattleCommand&)`.
    pub(super) fn battle_command(
        &mut self,
        phase_to_change_to: &mut u32,
        is_replaying_attack: &mut bool,
        attack_announce_failed: &mut bool,
        forced_attack: bool,
        forced_attack_done: &mut bool,
        repeat_battle_phase: &mut bool,
        second_battle_phase_is_optional: &mut bool,
        state: BattleStep,
    ) -> Flow {
        let tp = self.infos.turn_player;
        let ti = usize::from(tp.id());
        // Upstream passes `is_flag(DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP)` as the `skip_new` of
        // every PointEvent inside the Damage Step: with the flag, no new activation window
        // opens after a chain resolves in a damage substep (Goat Format).
        let single_chain = self.field.is_flag(c::DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP);
        match state {
            BattleStep::Begin => {
                if !self.core.battle.chain_attack {
                    self.core.battle.chain_attacker_id = 0;
                    self.core.battle.chain_attack_target = None;
                }
                self.core.battle.attack_player = false;
                self.core.battle.attacker = None;
                self.core.battle.attack_target = None;
                self.core.chains.select_chains.clear();
                self.core.triggers.nil_event.event_code = c::EVENT_FREE_CHAIN as u32;
                let skip_bp = self
                    .filter_player_effect(tp.id(), c::EFFECT_SKIP_BP)
                    .first()
                    .copied();
                if skip_bp.is_some() || self.core.battle.force_turn_end {
                    *phase_to_change_to = 2;
                    *repeat_battle_phase = !self
                        .filter_player_effect(tp.id(), c::EFFECT_BP_TWICE)
                        .is_empty();
                    if self.core.battle.force_turn_end
                        || skip_bp.is_some_and(|e| self.effects[e.0 as usize].value == 0)
                    {
                        self.reset_phase(c::PHASE_BATTLE_STEP as u32);
                        self.adjust_all();
                        self.infos.phase = c::PHASE_BATTLE as u32;
                        emit!(self, |w| {
                            w.u8(c::MSG_BATTLE_STEP as u8).u8(c::BATTLE_STEP_END_STEP);
                        });
                        self.proc.emplace(Unit::PhaseEvent {
                            phase: c::PHASE_BATTLE as u32,
                            is_opponent: false,
                            priority_passed: false,
                        });
                    } else {
                        self.core.hint_timing[ti] = 0;
                        self.reset_phase(c::PHASE_BATTLE as u32);
                        self.adjust_all();
                    }
                    return Flow::goto(BattleStep::PhaseCheck);
                }
                let nil_event = self.core.triggers.nil_event.clone();
                let activates: Vec<crate::ids::EffectId> = self
                    .field
                    .effects
                    .activate
                    .range(c::EVENT_FREE_CHAIN as u32);
                for e in activates {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5])
                        && self.effect_get_speed(e) > 1
                    {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let quick: Vec<crate::ids::EffectId> =
                    self.field.effects.quick_o.range(c::EVENT_FREE_CHAIN as u32);
                for e in quick {
                    self.effect_set_activate_location(e);
                    if self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5]) {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let continuous: Vec<crate::ids::EffectId> = self
                    .field
                    .effects
                    .continuous
                    .range(c::EVENT_FREE_CHAIN as u32);
                for e in continuous {
                    if self.effect_handler_player(e) == tp.id()
                        && self.effect_is_activateable(e, tp.id(), &nil_event, [false; 5])
                    {
                        self.core
                            .chains
                            .select_chains
                            .push(crate::chain::Chain::new(e));
                    }
                }
                let mzone: Vec<CardId> = self.field.players[ti]
                    .mzone
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                // face-up attack position monsters that have not announced an attack yet
                let mut attackable = Vec::new();
                let mut first_attack = Vec::new();
                let mut must_attack = Vec::new();
                if self
                    .filter_player_effect(tp.id(), c::EFFECT_CANNOT_ATTACK_ANNOUNCE)
                    .is_empty()
                {
                    for id in mzone {
                        if !self.card_is_capable_attack_announce(id) {
                            continue;
                        }
                        let chain_attack = self.core.battle.chain_attack
                            && self.core.battle.chain_attacker_id
                                == self.cards[id.0 as usize].fieldid;
                        let (_, targets) = self.get_attack_target(id, chain_attack, true);
                        if targets.is_empty() && !self.cards[id.0 as usize].direct_attackable {
                            continue;
                        }
                        attackable.push(id);
                        if self
                            .card_is_affected_by_effect(id, c::EFFECT_FIRST_ATTACK as u32)
                            .is_some()
                        {
                            first_attack.push(id);
                        }
                        if self
                            .card_is_affected_by_effect(id, c::EFFECT_MUST_ATTACK as u32)
                            .is_some()
                        {
                            must_attack.push(id);
                        }
                    }
                }
                if !first_attack.is_empty() {
                    attackable = first_attack;
                }
                self.core.battle.attackable = attackable;
                self.core.battle.to_m2 = !self.field.is_flag(c::DUEL_NO_MAIN_PHASE_2);
                self.core.battle.to_ep = true;
                if !must_attack.is_empty()
                    || !self
                        .filter_player_effect(tp.id(), c::EFFECT_CANNOT_M2)
                        .is_empty()
                    || self.core.battle.force_turn_end
                {
                    self.core.battle.to_m2 = false;
                }
                if !must_attack.is_empty() {
                    self.core.battle.to_ep = false;
                }
                self.core.battle.attack_cancelable = true;
                self.core.battle.attack_cost_paid = 0;
                self.proc.emplace(Unit::SelectBattleCmd { player: tp });
                Flow::Next
            }
            BattleStep::Choose => {
                let choice = self.returns_i32();
                let ctype = choice & 0xffff;
                if *forced_attack_done || (ctype != 0 && ctype != 1) {
                    // the end of the Battle Phase; `phase_to_change_to` is ignored after a forced attack
                    *phase_to_change_to = ctype as u32;
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_EVENT as u8)
                            .u8(tp.opponent().id())
                            .u64(29);
                    });
                    self.core.chains.select_chains.clear();
                    self.core.hint_timing[ti] = timing::BATTLE_STEP_END;
                    self.proc.emplace(Unit::QuickEffect {
                        skip_freechain: false,
                        priority_player: tp.opponent(),
                        is_opponent: false,
                    });
                    self.core.triggers.priorities[ti] = true;
                    self.core.triggers.priorities[usize::from(tp.opponent().id())] = false;
                    return Flow::goto(BattleStep::ClearChain);
                }
                if ctype == 1 {
                    let sel = ((choice as u32) >> 16) as usize;
                    let attacker = if forced_attack {
                        self.core.battle.attacker.expect("a forced attacker")
                    } else {
                        self.core.battle.attackable[sel]
                    };
                    self.core.battle.attacker = Some(attacker);
                    *attack_announce_failed = false;
                    let k = &mut self.cards[attacker.0 as usize];
                    k.status &= !(c::STATUS_ATTACK_CANCELED as u32);
                    k.attack_controler = k.controller;
                    let fid = k.fieldid;
                    self.core.battle.pre_field[0] = self.cards[attacker.0 as usize].fieldid_r;
                    if self.core.battle.chain_attack && self.core.battle.chain_attacker_id != fid {
                        self.core.battle.chain_attack = false;
                        self.core.battle.chain_attacker_id = 0;
                    }
                    let mut costs = self.filter_player_effect(tp.id(), c::EFFECT_ATTACK_COST);
                    // the card's `filter_effect` sorts the whole set (player effects included) by effect id
                    costs.extend(self.card_filter_effect(
                        attacker,
                        c::EFFECT_ATTACK_COST as u32,
                        false,
                    ));
                    costs.sort_by_key(|e| self.effects[e.0 as usize].id);
                    let costs: Vec<crate::ids::EffectId> = costs
                        .into_iter()
                        .filter(|e| self.effects[e.0 as usize].operation != 0)
                        .collect();
                    if !costs.is_empty() {
                        self.core.battle.attack_cancelable = false;
                    }
                    if costs.len() > 1 {
                        self.core.chains.tpchain = costs;
                        self.proc.emplace(Unit::SortChain { player: tp });
                        return Flow::goto(BattleStep::Costs);
                    }
                    if let Some(&e) = costs.first() {
                        let nil = self.core.triggers.nil_event.clone();
                        self.events.sub_solving_event.push(nil);
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: e,
                            player: tp.id(),
                        });
                        self.adjust_all();
                    }
                    return Flow::goto(BattleStep::Attacker);
                }
                if ctype == 0 {
                    let sel = ((choice as u32) >> 16) as usize;
                    let mut chain = self.core.chains.select_chains.remove(sel);
                    let e = chain.triggering_effect;
                    if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_CONTINUOUS != 0 {
                        self.core.chains.select_chains.clear();
                        let (player, evt) = (
                            self.effect_handler_player(e),
                            self.core.triggers.nil_event.clone(),
                        );
                        self.solve_continuous_effect(player, e, evt);
                        return Flow::goto(BattleStep::FreeChain);
                    }
                    let handler = self.handler_of(e);
                    chain.flag = 0;
                    chain.chain_id =
                        u16::try_from(self.field.next_field_id() & 0xffff).expect("masked");
                    chain.evt = crate::chain::TEvent {
                        event_code: self.effects[e.0 as usize].code,
                        event_player: crate::chain::PLAYER_NONE,
                        reason_player: crate::chain::PLAYER_NONE,
                        ..Default::default()
                    };
                    self.chain_set_triggering_state(&mut chain, handler);
                    chain.triggering_player = tp.id();
                    self.core.chains.new_chains.push(chain);
                    self.cards[handler.0 as usize].status |= c::STATUS_CHAINING as u32;
                    self.effect_dec_count(e, tp.id());
                    self.core.chains.select_chains.clear();
                    self.proc.emplace(Unit::AddChain);
                    self.proc.emplace(Unit::QuickEffect {
                        skip_freechain: false,
                        priority_player: tp.opponent(),
                        is_opponent: false,
                    });
                    self.core.triggers.priorities = [false; 2];
                    return Flow::Next;
                }
                *phase_to_change_to = ctype as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_EVENT as u8)
                        .u8(tp.opponent().id())
                        .u64(29);
                });
                self.core.chains.select_chains.clear();
                self.core.hint_timing[ti] = timing::BATTLE_STEP_END;
                self.proc.emplace(Unit::QuickEffect {
                    skip_freechain: false,
                    priority_player: tp.opponent(),
                    is_opponent: false,
                });
                self.core.triggers.priorities[ti] = true;
                self.core.triggers.priorities[usize::from(tp.opponent().id())] = false;
                Flow::goto(BattleStep::ClearChain)
            }
            BattleStep::Chain => {
                // the chain started by a battle-command activation resolves, then the command window restarts
                self.clear_chain_limit();
                let chained: Vec<CardId> = self
                    .core
                    .chains
                    .current_chain
                    .iter()
                    .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                    .collect();
                for h in chained {
                    self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                }
                self.proc.emplace(Unit::SolveChain {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            BattleStep::Attacker => {
                *is_replaying_attack = false;
                let attacker = self.core.battle.attacker.expect("attacking");
                if self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED != 0 {
                    *attack_announce_failed = true;
                    return Flow::goto(BattleStep::Declare);
                }
                // cancel the attack cost
                if self.core.battle.attack_cost_paid != 1 && !self.core.battle.attack_cancelable {
                    if forced_attack {
                        self.set_returns_i32(2);
                        return Flow::goto(BattleStep::Choose);
                    }
                    return Flow::Restart;
                }
                if forced_attack {
                    return Flow::goto(BattleStep::Declare);
                }
                Flow::Next
            }
            BattleStep::Target => {
                // select the attack target (the replay start point)
                self.core.battle.attack_player = false;
                self.return_cards = super::cards::ReturnCards::default();
                let attacker = self.core.battle.attacker.expect("attacking");
                let (atype, targets) =
                    self.get_attack_target(attacker, self.core.battle.chain_attack, true);
                let different_must: std::collections::BTreeSet<EffectId> = self
                    .core
                    .battle
                    .must_attack_map
                    .iter()
                    .map(|&(e, _)| e)
                    .collect();
                let patrician = !self
                    .filter_player_effect(tp.id(), c::EFFECT_PATRICIAN_OF_DARKNESS)
                    .is_empty();
                self.core.selection.select_cards = targets;
                if self.cards[attacker.0 as usize].direct_attackable {
                    if self.core.selection.select_cards.is_empty() {
                        self.set_returns_i32(-2); // direct attack
                        return Flow::goto(BattleStep::Confirm);
                    }
                    if patrician {
                        self.proc.emplace(Unit::SelectEffectYesNo {
                            player: tp.opponent(),
                            description: 31,
                            card: attacker,
                        });
                    } else {
                        self.proc.emplace(Unit::SelectYesNo {
                            player: tp,
                            description: 31,
                        });
                    }
                    return Flow::Next;
                }
                if self.core.selection.select_cards.is_empty() {
                    *attack_announce_failed = true;
                    return Flow::goto(BattleStep::Declare);
                }
                if patrician || (atype == 3 && different_must.len() != 1) {
                    // the opponent chooses the target
                    if self.core.selection.select_cards.len() == 1 {
                        self.return_cards
                            .list
                            .push(self.core.selection.select_cards[0]);
                    } else {
                        let k = &self.cards[attacker.0 as usize];
                        emit!(self, |w| {
                            w.u8(c::MSG_CARD_SELECTED as u8).u32(1);
                            k.write_info_location(w);
                        });
                        emit!(self, |w| {
                            w.u8(c::MSG_HINT as u8)
                                .u8(c::HINT_SELECTMSG as u8)
                                .u8(tp.opponent().id())
                                .u64(549);
                        });
                        self.proc.emplace(Unit::SelectCard {
                            player: tp.opponent(),
                            cancelable: false,
                            min: 1,
                            max: 1,
                        });
                        if !patrician
                            && atype == 3
                            && self.core.battle.must_attack_map.len() != different_must.len()
                        {
                            return Flow::goto(BattleStep::FreeChainPick);
                        }
                    }
                } else {
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(tp.id())
                            .u64(549);
                    });
                    let cancelable = self.core.battle.attack_cancelable;
                    self.proc.emplace(Unit::SelectCard {
                        player: tp,
                        cancelable,
                        min: 1,
                        max: 1,
                    });
                }
                Flow::goto(BattleStep::Confirm)
            }
            BattleStep::DirectAnswer => {
                // the answer of "direct attack or not"
                if self.returns_i32() != 0 {
                    self.set_returns_i32(-2);
                } else if !self.core.selection.select_cards.is_empty() {
                    let opposel = !self
                        .filter_player_effect(tp.id(), c::EFFECT_PATRICIAN_OF_DARKNESS)
                        .is_empty();
                    let sel_player = if opposel { tp.opponent() } else { tp };
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(sel_player.id())
                            .u64(549);
                    });
                    let cancelable = self.core.battle.attack_cancelable && !opposel;
                    self.proc.emplace(Unit::SelectCard {
                        player: sel_player,
                        cancelable,
                        min: 1,
                        max: 1,
                    });
                } else {
                    *attack_announce_failed = true;
                    return Flow::goto(BattleStep::Declare);
                }
                Flow::Next
            }
            BattleStep::Confirm => {
                if self.return_cards.canceled {
                    // cancel the attack manually
                    if *is_replaying_attack {
                        return Flow::goto(BattleStep::Store);
                    }
                    if forced_attack {
                        self.set_returns_i32(2);
                        return Flow::goto(BattleStep::Choose);
                    }
                    return Flow::Restart;
                }
                self.core.battle.attack_target = if self.returns_i32() == -2 {
                    None
                } else {
                    Some(self.return_cards.list[0])
                };
                self.core.battle.pre_field[1] = self
                    .core
                    .battle
                    .attack_target
                    .map_or(0, |t| self.cards[t.0 as usize].fieldid_r);
                Flow::Next
            }
            BattleStep::Declare => {
                let attacker = self.core.battle.attacker.expect("an attacker is selected");
                if !*is_replaying_attack {
                    self.core.phase_action = true;
                    self.core.counts.activity[self.infos.turn_player as usize]
                        [super::ACT_ATTACK] += 1;
                    self.check_card_counter(attacker, 5, self.infos.turn_player as u8);
                    self.cards[attacker.0 as usize].attack_announce_count += 1;
                }
                if *attack_announce_failed {
                    self.cards[attacker.0 as usize].announce_count += 1;
                    self.core.battle.chain_attack = false;
                    if forced_attack {
                        self.set_returns_i32(2);
                        return Flow::goto(BattleStep::Choose);
                    }
                    return Flow::Restart;
                }
                Flow::Next
            }
            BattleStep::Announce => {
                self.core.battle.attack_cancelable = true;
                let attacker = self.core.battle.attacker.expect("attacking");
                let (cards, target) = (&self.cards, self.core.battle.attack_target);
                emit!(self, |w| {
                    w.u8(c::MSG_ATTACK as u8);
                    cards[attacker.0 as usize].write_info_location(w);
                    write_location_or_none(w, cards, target);
                });
                if let Some(t) = self.core.battle.attack_target {
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_BE_BATTLE_TARGET as u32,
                        None,
                        0,
                        0,
                        tp.opponent().id(),
                        0,
                    );
                    self.raise_event(
                        Some(t),
                        c::EVENT_BE_BATTLE_TARGET as u32,
                        None,
                        0,
                        0,
                        tp.opponent().id(),
                        0,
                    );
                }
                self.core.battle.attack_rollback = false;
                self.core.battle.opp_mzone = self.field.players[usize::from(tp.opponent().id())]
                    .mzone
                    .iter()
                    .flatten()
                    .map(|&id| self.cards[id.0 as usize].fieldid_r)
                    .collect();
                if !*is_replaying_attack {
                    self.raise_single_event(
                        attacker,
                        None,
                        c::EVENT_ATTACK_ANNOUNCE as u32,
                        None,
                        0,
                        0,
                        tp.id(),
                        0,
                    );
                    self.raise_event(
                        Some(attacker),
                        c::EVENT_ATTACK_ANNOUNCE as u32,
                        None,
                        0,
                        0,
                        tp.id(),
                        0,
                    );
                }
                self.cards[attacker.0 as usize].attack_controler =
                    self.cards[attacker.0 as usize].controller;
                self.core.battle.pre_field[0] = self.cards[attacker.0 as usize].fieldid_r;
                self.process_single_event();
                self.process_instant_event();
                self.core.hint_timing[ti] = timing::ATTACK;
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Next
            }
            BattleStep::SkipCheck => {
                let attacker = self.core.battle.attacker.expect("attacking");
                if !self
                    .filter_player_effect(tp.id(), c::EFFECT_SKIP_BP)
                    .is_empty()
                    || self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED
                        != 0
                    || self.core.battle.attack_rollback
                {
                    return Flow::goto(BattleStep::Check);
                }
                self.hint_event(24);
                self.core.hint_timing = [timing::BATTLE_PHASE; 2];
                self.proc.subunits.push(Frame {
                    unit: Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    },
                    step: super::Step::index(super::PointStep::FreeChainA),
                });
                Flow::Next
            }
            BattleStep::SkipAnswer => {
                if self.returns_i32() != 0 {
                    return Flow::goto(BattleStep::SkipCheck);
                }
                self.adjust_all();
                Flow::Next
            }
            BattleStep::Check => {
                let attacker = self.core.battle.attacker.expect("attacking");
                if self
                    .card_is_affected_by_effect(attacker, c::EFFECT_ATTACK_DISABLED as u32)
                    .is_some()
                {
                    self.card_reset(
                        attacker,
                        c::EFFECT_ATTACK_DISABLED as u32,
                        c::RESET_CODE as u32,
                    );
                    emit!(self, |w| {
                        w.u8(c::MSG_ATTACK_DISABLED as u8);
                    });
                    self.cards[attacker.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                }
                if !self
                    .filter_player_effect(tp.id(), c::EFFECT_SKIP_BP)
                    .is_empty()
                    || self.cards[attacker.0 as usize].status as u64 & c::STATUS_ATTACK_CANCELED
                        != 0
                {
                    return Flow::goto(BattleStep::Store);
                }
                // go to the damage step
                if !self.core.battle.attack_rollback {
                    let target = self
                        .core
                        .battle
                        .attack_target
                        .map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                    let k = &mut self.cards[attacker.0 as usize];
                    k.announce_count += 1;
                    k.announced_cards.add(target);
                    self.attack_all_target_check();
                    return Flow::goto(BattleStep::DamageBegin);
                }
                let (_, cv) = self.get_attack_target(attacker, self.core.battle.chain_attack, true);
                if cv.is_empty() && !self.cards[attacker.0 as usize].direct_attackable {
                    return Flow::goto(BattleStep::Store);
                }
                // replay
                if self.field.is_flag(c::DUEL_STORE_ATTACK_REPLAYS)
                    && !self.core.battle.chain_attack
                {
                    self.set_returns_i32(0);
                } else if self
                    .card_is_affected_by_effect(attacker, c::EFFECT_MUST_ATTACK as u32)
                    .is_none()
                {
                    self.proc.emplace(Unit::SelectYesNo {
                        player: tp,
                        description: 30,
                    });
                } else {
                    self.set_returns_i32(1);
                    self.core.battle.attack_cancelable = false;
                }
                Flow::Next
            }
            BattleStep::ReplayAnswer => {
                // the answer of "replay or not"
                if self.returns_i32() != 0 {
                    *is_replaying_attack = true;
                    *attack_announce_failed = false;
                    return Flow::goto(BattleStep::Target);
                }
                Flow::Next
            }
            BattleStep::Store => {
                let attacker = self.core.battle.attacker.expect("attacking");
                let store = self.field.is_flag(c::DUEL_STORE_ATTACK_REPLAYS)
                    && !self.core.battle.chain_attack;
                let k = &self.cards[attacker.0 as usize];
                if k.fieldid_r == self.core.battle.pre_field[0]
                    && (!store || k.status as u64 & c::STATUS_ATTACK_CANCELED != 0)
                {
                    let target = self
                        .core
                        .battle
                        .attack_target
                        .map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                    let k = &mut self.cards[attacker.0 as usize];
                    k.announce_count += 1;
                    k.announced_cards.add(target);
                    self.attack_all_target_check();
                }
                self.core.battle.chain_attack = false;
                self.reset_phase(c::PHASE_DAMAGE as u32);
                self.adjust_all();
                if forced_attack {
                    self.set_returns_i32(2);
                    return Flow::goto(BattleStep::Choose);
                }
                Flow::Restart
            }
            BattleStep::Costs => {
                // the sorted attack costs
                for e in std::mem::take(&mut self.core.chains.tpchain) {
                    let nil = self.core.triggers.nil_event.clone();
                    self.events.sub_solving_event.push(nil);
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: e,
                        player: tp.id(),
                    });
                    self.adjust_all();
                }
                Flow::goto(BattleStep::Attacker)
            }
            BattleStep::FreeChain => {
                // after a continuous `EVENT_FREE_CHAIN` effect chosen from the battle list
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Restart
            }
            // EFFECT_MUST_ATTACK_MONSTER where an effect affects more than 1 monster
            BattleStep::FreeChainPick => {
                let selected = self.return_cards.list[0];
                let effect = self
                    .core
                    .battle
                    .must_attack_map
                    .iter()
                    .find(|&&(_, t)| t == selected)
                    .map(|&(e, _)| e)
                    .expect("the selected card came from the map");
                let same: Vec<CardId> = self
                    .core
                    .battle
                    .must_attack_map
                    .iter()
                    .filter(|&&(e, _)| e == effect)
                    .map(|&(_, t)| t)
                    .collect();
                if same.len() < 2 {
                    self.core.battle.attack_target = Some(selected);
                    self.core.battle.pre_field[1] = self.cards[selected.0 as usize].fieldid_r;
                    return Flow::goto(BattleStep::Confirm);
                }
                self.core.selection.select_cards = same;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(tp.id())
                        .u64(549);
                });
                let cancelable = self.core.battle.attack_cancelable;
                self.proc.emplace(Unit::SelectCard {
                    player: tp,
                    cancelable,
                    min: 1,
                    max: 1,
                });
                Flow::goto(BattleStep::Confirm)
            }
            BattleStep::DamageBegin => {
                self.infos.phase = c::PHASE_DAMAGE as u32;
                self.core.battle.chain_attack = false;
                *is_replaying_attack = false;
                self.core.battle.damage_calculated = false;
                self.core.adjust.selfdes_disabled = true;
                self.core.adjust.flip_delayed = true;
                let attacker = self.core.battle.attacker.expect("attacking");
                self.cards[attacker.0 as usize].attack_controler =
                    self.cards[attacker.0 as usize].controller;
                self.core.battle.pre_field[0] = self.cards[attacker.0 as usize].fieldid_r;
                if let Some(t) = self.core.battle.attack_target {
                    self.cards[t.0 as usize].attack_controler = self.cards[t.0 as usize].controller;
                    self.core.battle.pre_field[1] = self.cards[t.0 as usize].fieldid_r;
                } else {
                    self.core.battle.pre_field[1] = 0;
                }
                let target = self
                    .core
                    .battle
                    .attack_target
                    .map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                let k = &mut self.cards[attacker.0 as usize];
                k.attacked_count += 1;
                k.attacked_cards.add(target);
                self.core.battle.battled_count[ti] += 1;
                self.adjust_all();
                Flow::Next
            }
            BattleStep::DamageStart => {
                emit!(self, |w| {
                    w.u8(c::MSG_DAMAGE_STEP_START as u8);
                });
                if let Some(a) = self.core.battle.attacker {
                    self.raise_single_event(
                        a,
                        None,
                        c::EVENT_BATTLE_START as u32,
                        None,
                        0,
                        0,
                        0,
                        0,
                    );
                    if let Some(t) = self.core.battle.attack_target {
                        self.raise_single_event(
                            t,
                            None,
                            c::EVENT_BATTLE_START as u32,
                            None,
                            0,
                            0,
                            0,
                            1,
                        );
                    }
                }
                self.raise_event(None, c::EVENT_BATTLE_START as u32, None, 0, 0, 0, 0);
                self.process_single_event();
                self.process_instant_event();
                self.core.triggers.prev_point_event_had_trigger = false;
                let pending = !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty();
                if !self.field.is_flag(c::DUEL_6_STEP_BATLLE_STEP) || pending {
                    self.core.triggers.prev_point_event_had_trigger = pending;
                    self.hint_event(40);
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: single_chain,
                    });
                }
                Flow::Next
            }
            BattleStep::AttackCheckA => {
                if self.core.battle.attacker.is_some_and(|a| {
                    self.cards[a.0 as usize].status & c::STATUS_ATTACK_CANCELED as u32 != 0
                }) {
                    return Flow::goto(BattleStep::End);
                }
                if let Some(target) = self.core.battle.attack_target {
                    if let Some(a) = self.core.battle.attacker {
                        self.cards[a.0 as usize].temp_position = self.cards[a.0 as usize].position;
                    }
                    self.cards[target.0 as usize].temp_position =
                        self.cards[target.0 as usize].position;
                    let pos = self.cards[target.0 as usize].position;
                    self.core.battle.attack_target_was_facedown = pos & c::POS_FACEDOWN as u32 != 0;
                    if pos & c::POS_FACEDOWN as u32 != 0 {
                        self.change_position_one(target, pos >> 1, crate::chain::PLAYER_NONE, true);
                        self.adjust_all();
                    }
                }
                Flow::Next
            }
            BattleStep::RaiseDamage => {
                emit!(self, |w| {
                    w.u8(c::MSG_BATTLE_STEP as u8)
                        .u8(c::BATTLE_STEP_BEFORE_CALC);
                });
                if let Some(a) = self.core.battle.attacker {
                    self.raise_single_event(
                        a,
                        None,
                        c::EVENT_BATTLE_CONFIRM as u32,
                        None,
                        0,
                        0,
                        0,
                        0,
                    );
                }
                if let Some(t) = self.core.battle.attack_target {
                    if self.core.battle.attack_target_was_facedown {
                        self.core.battle.pre_field[1] = self.cards[t.0 as usize].fieldid_r;
                    }
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_BATTLE_CONFIRM as u32,
                        None,
                        0,
                        0,
                        0,
                        1,
                    );
                }
                self.raise_event(None, c::EVENT_BATTLE_CONFIRM as u32, None, 0, 0, 0, 0);
                self.process_single_event();
                self.process_instant_event();
                if !self.field.is_flag(c::DUEL_6_STEP_BATLLE_STEP)
                    || !self.core.triggers.prev_point_event_had_trigger
                    || !self.core.triggers.new_fchain.is_empty()
                    || !self.core.triggers.new_ochain.is_empty()
                {
                    self.hint_event(41);
                    self.core.hint_timing[ti] = timing::DAMAGE_STEP;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: single_chain,
                    });
                }
                Flow::Next
            }
            BattleStep::AttackCheckB => {
                if self.core.battle.attacker.is_some_and(|a| {
                    self.cards[a.0 as usize].status & c::STATUS_ATTACK_CANCELED as u32 != 0
                }) {
                    return Flow::goto(BattleStep::End);
                }
                self.infos.phase = c::PHASE_DAMAGE_CAL as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_BATTLE_STEP as u8).u8(c::BATTLE_STEP_CALC);
                });
                self.adjust_all();
                Flow::Next
            }
            BattleStep::Preview => {
                // the damage preview, then EVENT_PRE_DAMAGE_CALCULATE
                self.damage_calculation(false);
                let attacker = self.core.battle.attacker.expect("attacking");
                self.raise_single_event(
                    attacker,
                    None,
                    c::EVENT_PRE_DAMAGE_CALCULATE as u32,
                    None,
                    0,
                    0,
                    0,
                    0,
                );
                if let Some(t) = self.core.battle.attack_target {
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_PRE_DAMAGE_CALCULATE as u32,
                        None,
                        0,
                        0,
                        0,
                        1,
                    );
                }
                self.raise_event_cards(
                    None,
                    c::EVENT_PRE_DAMAGE_CALCULATE as u32,
                    None,
                    0,
                    0,
                    0,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                self.hint_event(42);
                self.core.hint_timing[ti] = timing::DAMAGE_CAL;
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: single_chain,
                });
                Flow::Next
            }
            BattleStep::AttackCheckC => {
                if self.core.battle.attacker.is_some_and(|a| {
                    self.cards[a.0 as usize].status & c::STATUS_ATTACK_CANCELED as u32 != 0
                }) {
                    self.reset_phase(c::PHASE_DAMAGE_CAL as u32);
                    self.adjust_all();
                    self.infos.phase = c::PHASE_DAMAGE as u32;
                    return Flow::goto(BattleStep::End);
                }
                Flow::Next
            }
            BattleStep::Calculate => {
                self.damage_calculation(true);
                self.core.battle.battle_damage_arg = self.core.battle.battle_damage_change;
                if self.core.battle.battle_damage_change.is_none() {
                    let attacker = self.core.battle.attacker.expect("attacking");
                    let target = self.core.battle.attack_target;
                    let reason_card = self.core.battle.battle_reason_card;
                    let tp = self.infos.turn_player.id();
                    for p in [tp, 1 - tp] {
                        let amount = self.core.battle.battle_damage[usize::from(p)];
                        if amount == 0 {
                            continue;
                        }
                        let rc = reason_card.expect("damage has a reason card");
                        let rp = self.cards[rc.0 as usize]
                            .controller
                            .map_or(crate::chain::PLAYER_NONE, |pl| pl.id());
                        self.raise_single_event(
                            attacker,
                            None,
                            c::EVENT_PRE_BATTLE_DAMAGE as u32,
                            None,
                            0,
                            rp,
                            p,
                            amount,
                        );
                        if let Some(t) = target {
                            self.raise_single_event(
                                t,
                                None,
                                c::EVENT_PRE_BATTLE_DAMAGE as u32,
                                None,
                                0,
                                rp,
                                p,
                                amount,
                            );
                        }
                        self.raise_event(
                            Some(rc),
                            c::EVENT_PRE_BATTLE_DAMAGE as u32,
                            None,
                            0,
                            rp,
                            p,
                            amount,
                        );
                    }
                }
                self.process_single_event();
                self.process_instant_event();
                self.core.battle.damage_calculated = true;
                Flow::Next
            }
            BattleStep::AfterCalc => {
                self.infos.phase = c::PHASE_DAMAGE as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_BATTLE_STEP as u8).u8(c::BATTLE_STEP_AFTER_CALC);
                });
                self.core.hint_timing[ti] = 0;
                {
                    let attacker = self.core.battle.attacker.expect("attacking");
                    let target = self.core.battle.attack_target;
                    let fid_a = self.cards[attacker.0 as usize].fieldid_r;
                    let t = target.map(|t| (t, self.cards[t.0 as usize].fieldid_r));
                    self.cards[attacker.0 as usize].battled_cards.add(t);
                    if let Some(t) = target {
                        self.cards[t.0 as usize]
                            .battled_cards
                            .add(Some((attacker, fid_a)));
                    }
                }
                self.core.battle.chain_attack = false;
                let damchange = self.core.battle.battle_damage_arg.take();
                let reason_card = self.core.battle.battle_reason_card;
                let rp = reason_card
                    .and_then(|rc| self.cards[rc.0 as usize].controller)
                    .map_or(crate::chain::PLAYER_NONE, |pl| pl.id());
                for p in 0..2u8 {
                    let amount = self.core.battle.battle_damage[usize::from(p)];
                    if amount > 0 {
                        let (reason, reason_effect) = if damchange.is_some() {
                            (c::REASON_EFFECT as u32, damchange)
                        } else {
                            (c::REASON_BATTLE as u32, None)
                        };
                        self.proc.emplace(Unit::LpChange {
                            player: Player::from_id(p).expect("0 or 1"),
                            amount,
                            recover: false,
                            reason,
                            reason_effect,
                            reason_player: rp,
                            is_step: false,
                            reflected: false,
                            reason_card,
                        });
                    }
                }
                self.reset_phase(c::PHASE_DAMAGE_CAL as u32);
                self.adjust_all();
                Flow::Next
            }
            BattleStep::Destroyed => {
                // `battle_destroyed` was filled by the calculation; mark the cards to be destroyed
                let attacker = self.core.battle.attacker.expect("attacking");
                let target = self.core.battle.attack_target;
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
                    // upstream saves `temp.reason*` before overwriting them: a cancelled destruction restores them
                    card.temp_reason = (card.reason, card.reason_effect, card.reason_player);
                    card.reason_effect = None;
                    card.reason_card = other;
                    card.reason = c::REASON_BATTLE as u32;
                    card.reason_player =
                        other_controller.map_or(crate::chain::PLAYER_NONE, Player::id);
                    card.sendto = super::cards::SendToParam {
                        player: Some(card.owner),
                        position: c::POS_FACEUP as u32,
                        location: GRAVE,
                        sequence: 0,
                        check_cb: false,
                    };
                    card.status |= c::STATUS_DESTROY_CONFIRMED as u32;
                    // `EFFECT_BATTLE_DESTROY_REDIRECT` on the other monster sends a destroyed monster elsewhere
                    if let Some(o) = other {
                        let monster = self.cards[id.0 as usize].data.card_type
                            & (c::TYPE_MONSTER as u32)
                            != 0;
                        if let Some(redirect) = self
                            .card_is_affected_by_effect(o, c::EFFECT_BATTLE_DESTROY_REDIRECT as u32)
                            .filter(|_| monster)
                        {
                            let dest = self.effect_get_value(redirect, Some(id), &[]) as u32;
                            let card = &mut self.cards[id.0 as usize];
                            card.sendto.sequence = dest >> 16;
                            card.sendto.location = (dest & 0xffff) as u8;
                        }
                    }
                }
                for id in [Some(attacker), target].into_iter().flatten() {
                    self.cards[id.0 as usize].status &= !(c::STATUS_BATTLE_RESULT as u32);
                }
                self.core.battle.battle_destroy_rep.clear();
                self.core.chains.desrep_chain.clear();
                self.core.battle.battle_destroyed = des.clone();
                self.core.battle.battle_destroyed_group = None;
                if !des.is_empty() {
                    let g = self.new_event_group(des.clone());
                    self.core.battle.battle_destroyed_group = Some(g);
                    self.proc.emplace_at(
                        Unit::Destroy {
                            targets: des,
                            group: Some(g),
                            reason_effect: None,
                            reason: c::REASON_BATTLE as u32,
                            reason_player: crate::chain::PLAYER_NONE,
                        },
                        10,
                    );
                }
                Flow::Next
            }
            BattleStep::Kept => {
                // `Destroy` step 10 removed the cards an effect kept on the field
                if let Some(g) = self.core.battle.battle_destroyed_group.take() {
                    self.core.battle.battle_destroyed = self.groups[g.0 as usize].container.clone();
                }
                let rep = std::mem::take(&mut self.core.battle.battle_destroy_rep);
                if !rep.is_empty() {
                    self.destroy_cards(
                        rep,
                        None,
                        (c::REASON_EFFECT | c::REASON_REPLACE) as u32,
                        crate::chain::PLAYER_NONE,
                        0,
                    );
                }
                if !self.core.chains.desrep_chain.is_empty() {
                    self.proc.emplace_at(
                        Unit::OperationReplace {
                            effect: None,
                            group: None,
                            target: None,
                            is_destroy: false,
                        },
                        15,
                    );
                }
                self.adjust_all();
                Flow::Next
            }
            BattleStep::Mark => {
                for id in self.core.battle.battle_destroyed.clone() {
                    let card = &mut self.cards[id.0 as usize];
                    card.status |= c::STATUS_BATTLE_DESTROYED as u32;
                    card.status &= !(c::STATUS_DESTROY_CONFIRMED as u32);
                    self.card_filter_disable_related_cards(id);
                }
                self.core.adjust.selfdes_disabled = false;
                self.adjust_all();
                if self.field.is_flag(c::DUEL_6_STEP_BATLLE_STEP) {
                    // EVENT_BATTLE_END was here, but this timing does not exist in Master Rule 3+
                    if self.core.battle.effect_damage_step == 0 {
                        self.hint_event(45);
                        self.core.hint_timing[ti] = timing::DAMAGE_CAL;
                        self.proc.emplace(Unit::PointEvent {
                            skip_trigger: false,
                            skip_freechain: false,
                            skip_new: single_chain,
                        });
                    } else {
                        self.break_effect(true);
                    }
                }
                Flow::Next
            }
            BattleStep::Battled => {
                self.end_flip_delay();
                // EVENT_BATTLED, then (step 32) the chain window after the damage calculation
                let attacker = self.core.battle.attacker.expect("attacking");
                self.raise_single_event(
                    attacker,
                    None,
                    c::EVENT_BATTLED as u32,
                    None,
                    0,
                    crate::chain::PLAYER_NONE,
                    0,
                    0,
                );
                let mut battled = vec![attacker];
                if let Some(t) = self.core.battle.attack_target {
                    battled.push(t);
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_BATTLED as u32,
                        None,
                        0,
                        crate::chain::PLAYER_NONE,
                        0,
                        1,
                    );
                }
                self.raise_event_cards(
                    Some(battled),
                    c::EVENT_BATTLED as u32,
                    None,
                    0,
                    crate::chain::PLAYER_NONE,
                    0,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                if self.core.battle.effect_damage_step != 0 {
                    return Flow::Done;
                }
                // fall through to step 32 without yielding, as upstream does
                self.hint_event(43);
                self.core.hint_timing[0] |= timing::BATTLED;
                self.core.hint_timing[1] |= timing::BATTLED;
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: single_chain,
                });
                Flow::goto(BattleStep::Cleanup)
            }
            BattleStep::BattledWindow => {
                self.hint_event(43);
                self.core.hint_timing[0] |= timing::BATTLED;
                self.core.hint_timing[1] |= timing::BATTLED;
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: single_chain,
                });
                Flow::Next
            }
            BattleStep::Cleanup => {
                let des: Vec<CardId> = std::mem::take(&mut self.core.battle.battle_destroyed)
                    .into_iter()
                    .filter(|&id| self.cards[id.0 as usize].location == MZONE)
                    .collect();
                if !des.is_empty() {
                    self.proc.subunits.push(Frame {
                        unit: Unit::Destroy {
                            targets: des,
                            group: None,
                            reason_effect: None,
                            reason: c::REASON_BATTLE as u32,
                            reason_player: crate::chain::PLAYER_NONE,
                        },
                        step: super::Step::index(super::DestroyStep::Check),
                    });
                }
                self.adjust_all();
                Flow::Next
            }
            BattleStep::End => {
                emit!(self, |w| {
                    w.u8(c::MSG_BATTLE_STEP as u8).u8(c::BATTLE_STEP_DAMAGE_END);
                });
                self.core.battle.damage_calculated = true;
                self.core.adjust.selfdes_disabled = false;
                self.end_flip_delay();
                let attacker = self.core.battle.attacker.expect("attacking");
                let target = self.core.battle.attack_target;
                let destroyed = |s: &Self, id: CardId| {
                    let k = &s.cards[id.0 as usize];
                    k.status & c::STATUS_BATTLE_DESTROYED as u32 != 0
                        && u64::from(k.reason) & c::REASON_BATTLE != 0
                };
                let (mut ing, mut ed) = (Vec::new(), Vec::new());
                if let Some(t) = target.filter(|_| destroyed(self, attacker)) {
                    let r = self.cards[attacker.0 as usize].reason;
                    let tc = self.cards[t.0 as usize]
                        .controller
                        .map_or(crate::chain::PLAYER_NONE, |p| p.id());
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_BATTLE_DESTROYING as u32,
                        None,
                        r,
                        tc,
                        0,
                        1,
                    );
                    self.raise_single_event(
                        attacker,
                        None,
                        c::EVENT_BATTLE_DESTROYED as u32,
                        None,
                        r,
                        tc,
                        0,
                        0,
                    );
                    self.raise_single_event(
                        attacker,
                        None,
                        c::EVENT_DESTROYED as u32,
                        None,
                        r,
                        tc,
                        0,
                        0,
                    );
                    ing.push(t);
                    ed.push(attacker);
                }
                if let Some(t) = target.filter(|&t| destroyed(self, t)) {
                    let r = self.cards[t.0 as usize].reason;
                    let ac = self.cards[attacker.0 as usize]
                        .controller
                        .map_or(crate::chain::PLAYER_NONE, |p| p.id());
                    self.raise_single_event(
                        attacker,
                        None,
                        c::EVENT_BATTLE_DESTROYING as u32,
                        None,
                        r,
                        ac,
                        0,
                        0,
                    );
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_BATTLE_DESTROYED as u32,
                        None,
                        r,
                        ac,
                        0,
                        1,
                    );
                    self.raise_single_event(t, None, c::EVENT_DESTROYED as u32, None, r, ac, 0, 1);
                    ing.push(attacker);
                    ed.push(t);
                }
                if !ing.is_empty() {
                    self.raise_event_cards(
                        Some(ing),
                        c::EVENT_BATTLE_DESTROYING as u32,
                        None,
                        0,
                        0,
                        0,
                        0,
                    );
                }
                if !ed.is_empty() {
                    self.raise_event_cards(
                        Some(ed.clone()),
                        c::EVENT_BATTLE_DESTROYED as u32,
                        None,
                        0,
                        0,
                        0,
                        0,
                    );
                    self.raise_event_cards(Some(ed), c::EVENT_DESTROYED as u32, None, 0, 0, 0, 0);
                }
                self.raise_single_event(
                    attacker,
                    None,
                    c::EVENT_DAMAGE_STEP_END as u32,
                    None,
                    0,
                    0,
                    0,
                    0,
                );
                if let Some(t) = target {
                    self.raise_single_event(
                        t,
                        None,
                        c::EVENT_DAMAGE_STEP_END as u32,
                        None,
                        0,
                        0,
                        0,
                        1,
                    );
                }
                self.raise_event_cards(None, c::EVENT_DAMAGE_STEP_END as u32, None, 0, 0, 0, 0);
                for id in [Some(attacker), target].into_iter().flatten() {
                    self.cards[id.0 as usize].status &= !(c::STATUS_BATTLE_DESTROYED as u32);
                }
                self.process_single_event();
                self.process_instant_event();
                self.hint_event(44);
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: true,
                });
                Flow::goto(BattleStep::Finish)
            }
            BattleStep::Finish => {
                let attacker = self.core.battle.attacker.expect("attacking");
                for id in [Some(attacker), self.core.battle.attack_target]
                    .into_iter()
                    .flatten()
                {
                    let card = &mut self.cards[id.0 as usize];
                    card.status &=
                        !(c::STATUS_OPPO_BATTLE as u32 | c::STATUS_BATTLE_DESTROYED as u32);
                }
                self.infos.phase = c::PHASE_BATTLE_STEP as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_DAMAGE_STEP_END as u8);
                });
                self.reset_phase(c::PHASE_DAMAGE as u32);
                self.adjust_all();
                if forced_attack {
                    *forced_attack_done = true;
                    return Flow::goto(BattleStep::Choose);
                }
                if self.core.battle.effect_damage_step != 0 {
                    return Flow::Done;
                }
                Flow::Restart
            }
            BattleStep::ClearChain => {
                self.clear_chain_limit();
                if !self.core.chains.current_chain.is_empty() {
                    let handlers: Vec<CardId> = self
                        .core
                        .chains
                        .current_chain
                        .iter()
                        .filter_map(|ch| self.effect_get_handler(ch.triggering_effect))
                        .collect();
                    for h in handlers {
                        self.cards[h.0 as usize].status &= !(c::STATUS_CHAINING as u32);
                    }
                    self.proc.emplace(Unit::SolveChain {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                    return if forced_attack {
                        Flow::Next
                    } else {
                        Flow::Restart
                    };
                }
                self.reset_phase(c::PHASE_BATTLE_STEP as u32);
                self.adjust_all();
                Flow::Next
            }
            BattleStep::EndStep => {
                // normal end of the Battle Step: `EFFECT_BP_TWICE` allows a second Battle Phase (optional only when every effect's value is 1)
                *second_battle_phase_is_optional = true;
                let twice = self.filter_player_effect(tp.id(), c::EFFECT_BP_TWICE);
                for &e in &twice {
                    if self.effects[e.0 as usize].value == 0
                        || self.effect_get_value(e, None, &[]) != 1
                    {
                        *second_battle_phase_is_optional = false;
                        break;
                    }
                }
                *repeat_battle_phase = !twice.is_empty();
                self.infos.phase = c::PHASE_BATTLE as u32;
                emit!(self, |w| {
                    w.u8(c::MSG_BATTLE_STEP as u8).u8(c::BATTLE_STEP_END_STEP);
                });
                self.proc.emplace(Unit::PhaseEvent {
                    phase: c::PHASE_BATTLE as u32,
                    is_opponent: false,
                    priority_passed: false,
                });
                self.adjust_all();
                Flow::Next
            }
            BattleStep::PhaseCheck => {
                self.core.battle.attacker = None;
                self.core.battle.attack_target = None;
                if *repeat_battle_phase && *second_battle_phase_is_optional {
                    self.proc.emplace(Unit::SelectYesNo {
                        player: tp,
                        description: 32,
                    });
                    return Flow::Next;
                }
                self.returns = [
                    (*phase_to_change_to).to_le_bytes(),
                    u32::from(*repeat_battle_phase).to_le_bytes(),
                ]
                .concat();
                Flow::Done
            }
            BattleStep::PhaseChoice => {
                let bp_twice = self.returns_i32();
                self.returns =
                    [(*phase_to_change_to).to_le_bytes(), bp_twice.to_le_bytes()].concat();
                Flow::Done
            }
            BattleStep::Done => Flow::Next,
        }
    }

    fn player_affected(&mut self, player: u8, code: u64) -> Option<crate::ids::EffectId> {
        self.is_player_affected_by_effect(player, code)
    }

    /// Upstream: `field::calculate_battle_damage`: fills `core.battle.battle_damage` and returns which of
    /// the attacker and the target are destroyed by the battle. `EFFECT_BATTLE_DAMAGE_TO_EFFECT`
    /// (the damage becomes effect damage) leaves the damage unmodified and is kept in `core.battle.battle_damage_change`.
    fn calculate_battle_damage(&mut self) -> [bool; 2] {
        use crate::ids::EffectId;
        let attacker = self.core.battle.attacker.expect("attacking");
        let target = self.core.battle.attack_target;
        let pa = self.cards[attacker.0 as usize]
            .controller
            .expect("on the field")
            .id();
        let (aa, ad) = (self.atk(attacker), self.def(attacker));
        let mut a = aa;
        let mut damp = 0usize;
        let mut reason_card: Option<CardId> = None;
        let mut bd = [false; 2];
        let mut pierce = false;
        let mut dmg = [0u32; 2];
        if self.cards[attacker.0 as usize].position & c::POS_FACEUP_DEFENSE as u32 != 0 {
            if let Some(e) =
                self.card_is_affected_by_effect(attacker, c::EFFECT_DEFENSE_ATTACK as u32)
            {
                if self.effect_get_value(e, Some(attacker), &[]) != 0 {
                    a = ad;
                }
            }
        }
        if let Some(e) =
            self.card_is_affected_by_effect(attacker, c::EFFECT_CHANGE_BATTLE_STAT as u32)
        {
            a = self.effect_get_value(e, Some(attacker), &[]) as u32;
        }
        let pa_us = usize::from(pa);
        if let Some(t) = target {
            let (da, dd) = (self.atk(t), self.def(t));
            let pd = self.cards[t.0 as usize]
                .controller
                .expect("on the field")
                .id();
            let d = if let Some(e) =
                self.card_is_affected_by_effect(t, c::EFFECT_CHANGE_BATTLE_STAT as u32)
            {
                self.effect_get_value(e, Some(t), &[]) as u32
            } else if self.cards[t.0 as usize].position
                & (c::POS_FACEUP_ATTACK | c::POS_FACEDOWN_ATTACK) as u32
                != 0
            {
                da
            } else {
                dd
            };
            let attack_position = self.cards[t.0 as usize].position
                & (c::POS_FACEUP_ATTACK | c::POS_FACEDOWN_ATTACK) as u32
                != 0;
            if attack_position {
                if a > d {
                    damp = usize::from(pd);
                    dmg[damp] = a - d;
                    reason_card = Some(attacker);
                    bd[1] = true;
                } else if a < d {
                    damp = pa_us;
                    dmg[damp] = d - a;
                    reason_card = Some(t);
                    bd[0] = true;
                } else if a != 0 || self.field.is_flag(c::DUEL_0_ATK_DESTROYED) {
                    bd = [true; 2];
                }
            } else if a > d {
                let pierces = self.card_filter_effect(attacker, c::EFFECT_PIERCE as u32, true);
                if !pierces.is_empty() {
                    pierce = true;
                    let mut dp = [false; 2];
                    for &e in &pierces {
                        dp[1 - usize::from(self.effect_handler_player(e).min(1))] = true;
                    }
                    for i in 0..2 {
                        if dp[i] {
                            dmg[i] = a - d;
                        }
                    }
                    let mut double_damage = false;
                    for &e in &pierces {
                        if self.effect_get_value(e, None, &[]) == c::DOUBLE_DAMAGE as i64 {
                            double_damage = true;
                        }
                    }
                    if double_damage {
                        for i in 0..2 {
                            if dp[i] {
                                dmg[i] = dmg[i].wrapping_mul(2);
                            }
                        }
                    }
                    let mut both = dp[0] && dp[1];
                    if !both {
                        damp = if dp[0] { 0 } else { 1 };
                        if self
                            .card_is_affected_by_effect(
                                attacker,
                                c::EFFECT_BOTH_BATTLE_DAMAGE as u32,
                            )
                            .is_some()
                            || self
                                .card_is_affected_by_effect(t, c::EFFECT_BOTH_BATTLE_DAMAGE as u32)
                                .is_some()
                        {
                            dmg[1 - damp] = dmg[damp];
                            both = true;
                        }
                    }
                    let pd_us = usize::from(pd);
                    let mut reflect: [Option<EffectId>; 2] = [None, None];
                    reflect[pd_us] = self.card_is_affected_by_effect_for(
                        t,
                        c::EFFECT_REFLECT_BATTLE_DAMAGE as u32,
                        attacker,
                    );
                    if reflect[pd_us].is_none() {
                        reflect[pd_us] = self.player_affected(pd, c::EFFECT_REFLECT_BATTLE_DAMAGE);
                    }
                    reflect[1 - pd_us] = self.card_is_affected_by_effect_for(
                        attacker,
                        c::EFFECT_REFLECT_BATTLE_DAMAGE as u32,
                        t,
                    );
                    if reflect[1 - pd_us].is_none() {
                        reflect[1 - pd_us] =
                            self.player_affected(1 - pd, c::EFFECT_REFLECT_BATTLE_DAMAGE);
                    }
                    let mut also = [false; 2];
                    if !both
                        && (self
                            .card_is_affected_by_effect(t, c::EFFECT_ALSO_BATTLE_DAMAGE as u32)
                            .is_some()
                            || self
                                .player_affected(pd, c::EFFECT_ALSO_BATTLE_DAMAGE)
                                .is_some())
                    {
                        also[pd_us] = true;
                    }
                    if !both
                        && (self
                            .card_is_affected_by_effect(
                                attacker,
                                c::EFFECT_ALSO_BATTLE_DAMAGE as u32,
                            )
                            .is_some()
                            || self
                                .player_affected(1 - pd, c::EFFECT_ALSO_BATTLE_DAMAGE)
                                .is_some())
                    {
                        also[1 - pd_us] = true;
                    }
                    self.apply_reflect_also(both, damp, pa, reflect, also, &mut dmg);
                    let mut changes = self.card_filter_effect(
                        attacker,
                        c::EFFECT_CHANGE_BATTLE_DAMAGE as u32,
                        false,
                    );
                    changes.extend(self.card_filter_effect(
                        t,
                        c::EFFECT_CHANGE_BATTLE_DAMAGE as u32,
                        false,
                    ));
                    changes.extend(self.filter_player_effect(pa, c::EFFECT_CHANGE_BATTLE_DAMAGE));
                    changes
                        .extend(self.filter_player_effect(1 - pa, c::EFFECT_CHANGE_BATTLE_DAMAGE));
                    self.apply_damage_changes(changes, attacker, &mut dmg);
                    if self
                        .card_is_affected_by_effect(attacker, c::EFFECT_NO_BATTLE_DAMAGE as u32)
                        .is_some()
                        || self
                            .card_is_affected_by_effect_for(
                                t,
                                c::EFFECT_AVOID_BATTLE_DAMAGE as u32,
                                attacker,
                            )
                            .is_some()
                        || self
                            .player_affected(pd, c::EFFECT_AVOID_BATTLE_DAMAGE)
                            .is_some()
                    {
                        dmg[pd_us] = 0;
                    }
                    if self
                        .card_is_affected_by_effect(t, c::EFFECT_NO_BATTLE_DAMAGE as u32)
                        .is_some()
                        || self
                            .card_is_affected_by_effect_for(
                                attacker,
                                c::EFFECT_AVOID_BATTLE_DAMAGE as u32,
                                t,
                            )
                            .is_some()
                        || self
                            .player_affected(1 - pd, c::EFFECT_AVOID_BATTLE_DAMAGE)
                            .is_some()
                    {
                        dmg[1 - pd_us] = 0;
                    }
                    reason_card = Some(attacker);
                }
                bd[1] = true;
            } else if a < d {
                damp = pa_us;
                dmg[damp] = d - a;
                reason_card = Some(t);
            }
        } else if a != 0 {
            damp = 1 - pa_us;
            dmg[damp] = a;
            reason_card = Some(attacker);
        }
        let mut damchange = None;
        if let (Some(rc), false) = (reason_card, pierce) {
            damchange =
                self.card_is_affected_by_effect(rc, c::EFFECT_BATTLE_DAMAGE_TO_EFFECT as u32);
        }
        if let (Some(rc), false, None) = (reason_card, pierce, damchange) {
            let dam_card = if rc == attacker {
                target
            } else {
                Some(attacker)
            };
            let mut both = false;
            if self
                .card_is_affected_by_effect(rc, c::EFFECT_BOTH_BATTLE_DAMAGE as u32)
                .is_some()
                || dam_card.is_some_and(|d| {
                    self.card_is_affected_by_effect(d, c::EFFECT_BOTH_BATTLE_DAMAGE as u32)
                        .is_some()
                })
            {
                dmg[1 - damp] = dmg[damp];
                both = true;
            }
            let mut reflect: [Option<EffectId>; 2] = [None, None];
            if let Some(d) = dam_card {
                reflect[damp] = self.card_is_affected_by_effect_for(
                    d,
                    c::EFFECT_REFLECT_BATTLE_DAMAGE as u32,
                    rc,
                );
            }
            if reflect[damp].is_none() {
                reflect[damp] = self.player_affected(damp as u8, c::EFFECT_REFLECT_BATTLE_DAMAGE);
            }
            reflect[1 - damp] = match dam_card {
                Some(d) => self.card_is_affected_by_effect_for(
                    rc,
                    c::EFFECT_REFLECT_BATTLE_DAMAGE as u32,
                    d,
                ),
                None => None,
            };
            if reflect[1 - damp].is_none() {
                reflect[1 - damp] =
                    self.player_affected((1 - damp) as u8, c::EFFECT_REFLECT_BATTLE_DAMAGE);
            }
            let mut also = [false; 2];
            if !both
                && (dam_card.is_some_and(|d| {
                    self.card_is_affected_by_effect(d, c::EFFECT_ALSO_BATTLE_DAMAGE as u32)
                        .is_some()
                }) || self
                    .player_affected(damp as u8, c::EFFECT_ALSO_BATTLE_DAMAGE)
                    .is_some())
            {
                also[damp] = true;
            }
            if !both
                && (self
                    .card_is_affected_by_effect(rc, c::EFFECT_ALSO_BATTLE_DAMAGE as u32)
                    .is_some()
                    || self
                        .player_affected((1 - damp) as u8, c::EFFECT_ALSO_BATTLE_DAMAGE)
                        .is_some())
            {
                also[1 - damp] = true;
            }
            self.apply_reflect_also(both, damp, pa, reflect, also, &mut dmg);
            let mut changes =
                self.card_filter_effect(rc, c::EFFECT_CHANGE_BATTLE_DAMAGE as u32, false);
            if let Some(d) = dam_card {
                changes.extend(self.card_filter_effect(
                    d,
                    c::EFFECT_CHANGE_BATTLE_DAMAGE as u32,
                    false,
                ));
            }
            changes.extend(self.filter_player_effect(damp as u8, c::EFFECT_CHANGE_BATTLE_DAMAGE));
            changes.extend(
                self.filter_player_effect((1 - damp) as u8, c::EFFECT_CHANGE_BATTLE_DAMAGE),
            );
            self.apply_damage_changes(changes, rc, &mut dmg);
            if self
                .card_is_affected_by_effect(rc, c::EFFECT_NO_BATTLE_DAMAGE as u32)
                .is_some()
                || dam_card.is_some_and(|d| {
                    self.card_is_affected_by_effect_for(d, c::EFFECT_AVOID_BATTLE_DAMAGE as u32, rc)
                        .is_some()
                })
                || self
                    .player_affected(damp as u8, c::EFFECT_AVOID_BATTLE_DAMAGE)
                    .is_some()
            {
                dmg[damp] = 0;
            }
            if dam_card.is_some_and(|d| {
                self.card_is_affected_by_effect(d, c::EFFECT_NO_BATTLE_DAMAGE as u32)
                    .is_some()
            }) || dam_card.is_some_and(|d| {
                self.card_is_affected_by_effect_for(rc, c::EFFECT_AVOID_BATTLE_DAMAGE as u32, d)
                    .is_some()
            }) || self
                .player_affected((1 - damp) as u8, c::EFFECT_AVOID_BATTLE_DAMAGE)
                .is_some()
            {
                dmg[1 - damp] = 0;
            }
        }
        if dmg[0] == 0 && dmg[1] == 0 {
            reason_card = None;
        }
        self.core.battle.battle_damage = dmg;
        self.core.battle.battle_reason_card = reason_card;
        self.core.battle.battle_damage_change = damchange;
        bd
    }

    /// The reflect / also / both rearrangement of `calculate_battle_damage` (`pa` is the turn player).
    fn apply_reflect_also(
        &self,
        both: bool,
        damp: usize,
        pa: u8,
        reflect: [Option<crate::ids::EffectId>; 2],
        also: [bool; 2],
        dmg: &mut [u32; 2],
    ) {
        let pa = usize::from(pa);
        if both {
            // the turn player's effect applies first
            let hp = |e: Option<crate::ids::EffectId>| {
                e.map(|e| usize::from(self.effect_handler_player(e)))
            };
            if hp(reflect[pa]) == Some(pa) {
                dmg[1 - pa] += dmg[pa];
                dmg[pa] = 0;
            } else if hp(reflect[1 - pa]) == Some(pa) {
                dmg[pa] += dmg[1 - pa];
                dmg[1 - pa] = 0;
            } else if hp(reflect[pa]) == Some(1 - pa) {
                dmg[1 - pa] += dmg[pa];
                dmg[pa] = 0;
            } else if hp(reflect[1 - pa]) == Some(1 - pa) {
                dmg[pa] += dmg[1 - pa];
                dmg[1 - pa] = 0;
            }
        } else if reflect[damp].is_some() {
            if !also[1 - damp] {
                dmg[1 - damp] += dmg[damp];
                dmg[damp] = 0;
            } else {
                dmg[1 - damp] += dmg[damp];
                dmg[damp] = dmg[1 - damp];
            }
        } else if also[damp] {
            if reflect[1 - damp].is_none() {
                dmg[1 - damp] += dmg[damp];
            } else {
                dmg[1 - damp] += dmg[damp];
                dmg[damp] += dmg[1 - damp];
                dmg[1 - damp] = 0;
            }
        }
    }

    /// The `EFFECT_CHANGE_BATTLE_DAMAGE` loop (`reason_card` is the card the value functions see).
    fn apply_damage_changes(
        &mut self,
        mut changes: Vec<crate::ids::EffectId>,
        reason_card: CardId,
        dmg: &mut [u32; 2],
    ) {
        use crate::effects::CArg;
        changes.sort_by_key(|e| self.effects[e.0 as usize].id);
        for p in 0..2u8 {
            let (mut double_dam, mut half_dam, mut dam_value) = (false, false, -1i64);
            for &e in &changes {
                let val = if self.effects[e.0 as usize].flag[0]
                    & crate::effect_logic::flag::PLAYER_TARGET
                    == 0
                {
                    self.effect_get_value_args(
                        e,
                        &[CArg::Int(i64::from(p)), CArg::Card(reason_card)],
                    )
                } else if self.effect_is_target_player(e, p) {
                    self.effect_get_value_args(e, &[CArg::Card(reason_card)])
                } else {
                    -1
                };
                if val == c::DOUBLE_DAMAGE as i64 {
                    double_dam = true;
                } else if val == c::HALF_DAMAGE as i64 {
                    half_dam = true;
                } else if val > 0 {
                    dam_value = val;
                } else if val == 0 {
                    dam_value = 0;
                    break;
                }
            }
            if double_dam && half_dam {
                double_dam = false;
                half_dam = false;
            }
            let i = usize::from(p);
            if double_dam {
                dmg[i] = dmg[i].wrapping_mul(2);
            }
            if half_dam {
                dmg[i] /= 2;
            }
            if dam_value >= 0 && dmg[i] > 0 {
                dmg[i] = dam_value as u32;
            }
        }
    }

    /// Upstream: `field::calculate_battle_damage` and `BattleCommand` step 26, effect-free:
    /// sets `core.battle.battle_damage`, the `BATTLE_RESULT` statuses and announces `MSG_BATTLE`.
    fn damage_calculation(&mut self, announce: bool) {
        let attacker = self.core.battle.attacker.expect("attacking");
        let target = self.core.battle.attack_target;
        let pa = self.cards[attacker.0 as usize]
            .controller
            .expect("on the field");
        let (aa, ad) = (self.atk(attacker), self.def(attacker));
        let (mut da, mut dd) = (0, 0);
        let mut destroyed = self.calculate_battle_damage();
        if let Some(t) = target {
            da = self.atk(t);
            dd = self.def(t);
            let pd = self.cards[t.0 as usize].controller.expect("on the field");
            if pa != pd && announce {
                self.cards[attacker.0 as usize].status |= c::STATUS_OPPO_BATTLE as u32;
                self.cards[t.0 as usize].status |= c::STATUS_OPPO_BATTLE as u32;
            }
        }
        if !announce {
            // the step-24 preview only fills `battle_damage`; the statuses and MSG_BATTLE come at step 26
            return;
        }
        // EFFECT_INDESTRUCTABLE_BATTLE: the card survives and the effect's owner is hinted
        for (i, id) in [Some(attacker), target].into_iter().enumerate() {
            if let (true, Some(id), Some(other)) = (destroyed[i], id, [target, Some(attacker)][i]) {
                if let Some(e) = self.card_is_affected_by_effect_for(
                    id,
                    c::EFFECT_INDESTRUCTABLE_BATTLE as u32,
                    other,
                ) {
                    self.hint_card_of_effect(e);
                    destroyed[i] = false;
                }
            }
        }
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
        emit!(self, |w| {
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
    pub(super) fn select_battle_cmd(&mut self, player: Player, state: PromptState) -> Flow {
        if state == PromptState::Answer {
            let choice = self.returns_i32();
            let (t, sel) = ((choice & 0xffff) as u32, ((choice as u32) >> 16) as usize);
            let invalid = t > 3
                || (t == 0 && sel >= self.core.chains.select_chains.len())
                || (t == 1 && sel >= self.core.battle.attackable.len())
                || (t == 2 && !self.core.battle.to_m2)
                || (t == 3 && !self.core.battle.to_ep);
            if invalid {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            return Flow::Done;
        }
        self.core
            .chains
            .select_chains
            .sort_by_key(|ch| self.effects[ch.triggering_effect.0 as usize].id);
        let activations: Vec<(u32, u8, u8, u32, u64, u8)> = self
            .core
            .chains
            .select_chains
            .iter()
            .map(|ch| {
                let d = &self.effects[ch.triggering_effect.0 as usize];
                let k = &self.cards[self
                    .effect_get_handler(ch.triggering_effect)
                    .expect("an activated effect has a handler")
                    .0 as usize];
                let mode = self.effect_get_client_mode(ch.triggering_effect);
                (
                    k.data.code,
                    k.controller.map_or(2, Player::id),
                    k.location,
                    k.sequence,
                    d.description,
                    mode,
                )
            })
            .collect();
        let attackers = self.core.battle.attackable.clone();
        let (to_m2, to_ep) = (self.core.battle.to_m2, self.core.battle.to_ep);
        let cards = &self.cards;
        emit!(self, |w| {
            w.u8(c::MSG_SELECT_BATTLECMD as u8).u8(player.id());
            w.u32(activations.len() as u32);
            for &(code, controler, location, sequence, description, mode) in &activations {
                w.u32(code)
                    .u8(controler)
                    .u8(location)
                    .u32(sequence)
                    .u64(description)
                    .u8(mode);
            }
            w.u32(attackers.len() as u32);
            for &id in &attackers {
                let card = &cards[id.0 as usize];
                w.u32(card.data.code)
                    .u8(card.controller.map_or(2, Player::id))
                    .u8(card.location)
                    .u8(card.sequence as u8);
                w.u8(u8::from(card.direct_attackable));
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
