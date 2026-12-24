//! Moving a card onto the field and the prompts that go with it.
//!
//! Upstream: `Processors::SpellSet`, `MoveToField`, `SelectPlace`, `SelectPosition`, and
//! `field::move_card`, effect-free.

use super::{
    emit, timing, EquipStep, Flow, FusionState, MoveToFieldStep, PromptState, RemoveOverlayStep,
    RpsState, SelectReleaseStep, SortChainState, SpellSetGroupStep, SpellSetStep, Stage, TossStep,
    Unit, XyzOverlayStep,
};
use crate::api::Duel;
use crate::card::CardId;
use crate::field::{DECK, HAND, MZONE, SZONE};
use crate::types::constants as c;
use crate::types::Player;

/// Result of `field::get_useable_count`: free zones and the list of taken ones.
pub(super) struct Useable {
    pub(super) count: i32,
    #[allow(dead_code)] // upstream returns the used-zone mask too; no caller reads it yet
    pub(super) flag: u32,
}

impl Duel {
    pub(super) fn set_returns_byte(&mut self, index: usize, value: u8) {
        if self.returns.len() <= index {
            self.returns.resize(index + 1, 0);
        }
        self.returns[index] = value;
    }

    /// `returns.at<uint8_t>(index)`; zero when out of range (the C++ reads past the buffer).
    pub(crate) fn returns_byte(&self, index: usize) -> u8 {
        self.returns.get(index).copied().unwrap_or(0)
    }

    /// Upstream: `field::get_useable_count` without effects, for a card not in the Extra Deck.
    pub(super) fn useable_count(&self, player: Player, location: u8, zone: u32) -> Useable {
        let pf = &self.field.players[usize::from(player.id())];
        let taken = pf.disabled_location | pf.used_location;
        if location == MZONE {
            let forced = 0xff7f_ff7fu32;
            let flag = ((taken | !forced | !zone) & 0x1f) as u32;
            let count = 5 - flag.count_ones() as i32;
            let mut used = (pf.used_location & 0x1f).count_ones() as i32;
            let mut zones = 5;
            if self.field.is_flag(c::DUEL_EMZONE) {
                zones = 7;
                used += i32::from(pf.mzone[5].is_some()) + i32::from(pf.mzone[6].is_some());
            }
            Useable {
                count: count.min(zones - used),
                flag: flag | (1 << 5) | (1 << 6),
            }
        } else {
            let flag = (((taken >> 8) | !zone) & 0x1f) as u32;
            let count = 5 - flag.count_ones() as i32;
            let used = ((pf.used_location >> 8) & 0x1f).count_ones() as i32;
            Useable {
                count: count.min(5 - used),
                flag,
            }
        }
    }

    /// Upstream: `field::move_to_field` for the zones used so far.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        positions: u32,
        enable: bool,
        zone: u32,
    ) {
        self.move_to_field_confirm(
            target,
            move_player,
            player,
            location,
            positions,
            enable,
            zone,
            true,
        );
    }

    /// `field::move_to_field(card, move_player, player, destination, positions, enable, 0, zone)` as `Duel.MoveToField` calls it:
    /// `destination` may be a symbolic zone (`LOCATION_PZONE`, `FZONE`, `MMZONE`, `STZONE`, `EMZONE`), which fixes the zone mask.
    /// The early exits compare the destination as given (a card in the Spell/Trap Zone moved to `LOCATION_FZONE` is not skipped).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field_symbolic(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        destination: u16,
        positions: u32,
        enable: bool,
        zone: u32,
    ) -> Result<(), String> {
        let dest = u64::from(destination);
        let all = c::LOCATION_MZONE
            | c::LOCATION_MMZONE
            | c::LOCATION_EMZONE
            | c::LOCATION_SZONE
            | c::LOCATION_STZONE
            | c::LOCATION_PZONE
            | c::LOCATION_FZONE;
        if dest & all == 0 || positions == 0 {
            return Ok(());
        }
        let card = &self.cards[target.0 as usize];
        if dest & c::LOCATION_PZONE != 0
            && card.location == SZONE
            && card.pzone
            && Some(player) == card.controller
        {
            return Ok(());
        }
        if destination == u16::from(card.location) && Some(player) == card.controller {
            return Ok(());
        }
        let Some((location, zone, pzone)) = symbolic_destination(dest, zone) else {
            // upstream carries the odd location byte into the processor, which only knows the two zones
            return Err(
                "Duel.MoveToField to a location that is not a zone is not reproducible".into(),
            );
        };
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player,
            player,
            location,
            positions,
            enable,
            zone,
            confirm: true,
            ret: 0,
            location_reason: 0,
            pzone,
            rule: false,
        });
        Ok(())
    }

    /// `field::move_to_field(..., confirm)`: with `confirm` a single allowed zone is still asked for.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field_confirm(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        positions: u32,
        enable: bool,
        zone: u32,
        confirm: bool,
    ) {
        if positions == 0 {
            return;
        }
        let card = &self.cards[target.0 as usize];
        if location == card.location && Some(player) == card.controller {
            return;
        }
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player,
            player,
            location,
            positions,
            enable,
            zone,
            confirm,
            ret: 0,
            location_reason: 0,
            pzone: false,
            rule: false,
        });
    }

    /// `field::move_to_field(..., rule = FALSE, reason)` for a Normal Summon or Set (`LOCATION_REASON::SUMMON` / `SET`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field_reason(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        positions: u32,
        zone: u32,
        location_reason: u32,
    ) {
        if positions == 0 {
            return;
        }
        let card = &self.cards[target.0 as usize];
        if location == card.location && Some(player) == card.controller {
            return;
        }
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player,
            player,
            location,
            positions,
            enable: false,
            zone,
            confirm: true,
            ret: 0,
            location_reason,
            pzone: false,
            rule: false,
        });
    }

    /// `field::move_to_field(..., LOCATION_MZONE, ..., rule, LOCATION_REASON::SPSUMMON)`: a Special Summon into the
    /// Monster Zone. `rule` is TRUE for a summon procedure (the Extra Monster Zone bits of `zone` are then not
    /// offered on top of the zone count).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field_spsummon(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        positions: u32,
        zone: u32,
        rule: bool,
    ) {
        if positions == 0 {
            return;
        }
        let card = &self.cards[target.0 as usize];
        if MZONE == card.location && Some(player) == card.controller {
            return;
        }
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player,
            player,
            location: MZONE,
            positions,
            enable: false,
            zone,
            confirm: true,
            ret: 0,
            location_reason: crate::zones::LOCATION_REASON_SPSUMMON,
            pzone: false,
            rule,
        });
    }

    /// `field::move_to_field(..., ret = 2)`: a Trap Monster turned face-down returns to the Spell/Trap Zone.
    pub(crate) fn move_trap_monster_back(
        &mut self,
        target: CardId,
        player: Player,
        positions: u32,
    ) {
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player: player,
            player,
            location: SZONE,
            positions,
            enable: false,
            zone: 0xff,
            confirm: true,
            ret: 2,
            location_reason: 0,
            pzone: false,
            rule: false,
        });
    }

    /// `field::move_to_field(..., ret = 1, ..., LOCATION_REASON::RETURN_TOFIELD)`: returns a temporarily banished card (`Duel.ReturnToField`).
    pub(crate) fn return_to_field(
        &mut self,
        target: CardId,
        player: Player,
        location: u8,
        positions: u32,
        zone: u32,
    ) {
        if positions == 0 {
            return;
        }
        let card = &self.cards[target.0 as usize];
        if location == card.location && Some(player) == card.controller {
            return;
        }
        self.proc.emplace(Unit::MoveToField {
            target,
            move_player: player,
            player,
            location,
            positions,
            enable: true,
            zone,
            confirm: true,
            ret: 1,
            location_reason: 0x9,
            pzone: false,
            rule: false,
        });
    }

    pub(crate) fn move_card_pz(
        &mut self,
        player: Player,
        id: CardId,
        location: u8,
        sequence: u32,
        pzone: bool,
    ) -> bool {
        self.move_card(player, id, location, sequence, pzone)
    }

    pub(crate) fn move_card_public(
        &mut self,
        player: Player,
        id: CardId,
        location: u8,
        sequence: u32,
    ) -> bool {
        self.move_card(player, id, location, sequence, false)
    }

    /// Upstream: `field::move_card`. Moves within the Spell/Monster
    /// Zones are not ported.
    fn move_card(
        &mut self,
        player: Player,
        id: CardId,
        location: u8,
        sequence: u32,
        pzone: bool,
    ) -> bool {
        if !self.field.is_location_useable(player, location, sequence) {
            return false;
        }
        let mut location = location;
        let ed_types = self.field.extra_deck_types();
        if self.cards[id.0 as usize].is_extra_deck_monster(ed_types)
            && location & (crate::field::HAND | DECK) != 0
        {
            location = crate::field::EXTRA;
            self.cards[id.0 as usize].sendto.position = c::POS_FACEDOWN_DEFENSE as u32;
        }
        let card = &self.cards[id.0 as usize];
        let preplayer = card.controller;
        if card.location != 0 {
            if card.location == location && card.pzone == pzone {
                let (loc, seq) = (card.location, card.sequence);
                let ctl = preplayer.expect("a located card has a controller");
                if loc == DECK {
                    if ctl == player {
                        self.emit_move_pair(id, self.cards[id.0 as usize].data.code, |d| {
                            let pf = &mut d.field.players[usize::from(ctl.id())];
                            pf.main.remove(seq as usize);
                            if sequence == 1 {
                                pf.main.insert(0, id);
                            } else {
                                pf.main.push(id);
                                if sequence != 0 && !d.core.adjust.shuffle_check_disabled {
                                    d.core.adjust.shuffle_deck_check[usize::from(player.id())] =
                                        true;
                                }
                            }
                            d.field.reset_sequence(&mut d.cards, ctl, DECK);
                            d.cards[id.0 as usize].previous.controller = Some(ctl);
                        });
                        return true;
                    }
                    self.unplace_card(id);
                } else if u64::from(loc) & c::LOCATION_ONFIELD != 0 {
                    let (pre_seq, pre_ctl) = (seq, ctl);
                    if player == pre_ctl && sequence == pre_seq {
                        return false;
                    }
                    let free = {
                        let pf = &self.field.players[usize::from(player.id())];
                        let slots: &[Option<CardId>] =
                            if loc == MZONE { &pf.mzone } else { &pf.szone };
                        (sequence as usize) < slots.len() && slots[sequence as usize].is_none()
                    };
                    if !free {
                        return false;
                    }
                    let before = self.cards[id.0 as usize].clone();
                    self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                    if !self.core.chains.current_chain.is_empty()
                        && !self.core.chains.just_sent_cards.contains(&id)
                    {
                        self.core.chains.just_sent_cards.push(id);
                    }
                    {
                        let k = &mut self.cards[id.0 as usize];
                        k.previous.controller = k.controller;
                        k.previous.location = k.location;
                        k.previous.sequence = k.sequence;
                        k.previous.position = k.position;
                        k.previous.pzone = k.pzone;
                    }
                    let shift = if loc == MZONE { 0 } else { 8 };
                    {
                        let old = &mut self.field.players[usize::from(pre_ctl.id())];
                        if loc == MZONE {
                            old.mzone[pre_seq as usize] = None;
                        } else {
                            old.szone[pre_seq as usize] = None;
                        }
                        old.used_location &= !(1 << (pre_seq + shift));
                    }
                    {
                        let new = &mut self.field.players[usize::from(player.id())];
                        if loc == MZONE {
                            new.mzone[sequence as usize] = Some(id);
                        } else {
                            new.szone[sequence as usize] = Some(id);
                        }
                        new.used_location |= 1 << (sequence + shift);
                    }
                    {
                        let k = &mut self.cards[id.0 as usize];
                        k.controller = Some(player);
                        k.sequence = sequence;
                    }
                    if pre_ctl == player {
                        let card = &self.cards[id.0 as usize];
                        emit(&mut self.out, |w| {
                            w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                            before.write_info_location(w);
                            card.write_info_location(w);
                            w.u32(card.reason);
                        });
                    } else {
                        let fieldid = self.field.next_field_id();
                        self.cards[id.0 as usize].fieldid = fieldid;
                        self.mark_unique_violation(id);
                    }
                    return true;
                } else if loc == crate::field::HAND {
                    if ctl == player {
                        return false;
                    }
                    self.unplace_card(id);
                } else {
                    // a reorder inside the Graveyard, the banished zone or the Extra Deck
                    let len = {
                        let pf = &self.field.players[usize::from(ctl.id())];
                        match loc {
                            crate::field::GRAVE => pf.grave.len(),
                            crate::field::REMOVED => pf.removed.len(),
                            _ => pf.extra.len(),
                        }
                    };
                    if loc != crate::field::EXTRA && seq as usize == len - 1 {
                        return false;
                    }
                    self.emit_move_pair(id, self.cards[id.0 as usize].data.code, |d| {
                        let pf = &mut d.field.players[usize::from(ctl.id())];
                        let list = match loc {
                            crate::field::GRAVE => &mut pf.grave,
                            crate::field::REMOVED => &mut pf.removed,
                            _ => &mut pf.extra,
                        };
                        list.remove(seq as usize);
                        list.push(id);
                        d.field.reset_sequence(&mut d.cards, ctl, loc);
                    });
                    return true;
                }
            } else {
                // a Pendulum leaving the field for the Graveyard goes face-up to the Extra Deck
                let on_field = (card.location == MZONE
                    && card.status as u64 & c::STATUS_SUMMON_DISABLED == 0)
                    || (card.location == SZONE
                        && card.status as u64 & c::STATUS_ACTIVATE_DISABLED == 0);
                // (`card::is_capable_send_to_extra` with the card's own reason: an EFFECT_CANNOT_TO_DECK effect or a player
                // restriction keeps it in the Graveyard)
                let (reason, reason_effect) = (card.reason, card.reason_effect);
                if card.is_pendulum()
                    && location == crate::field::GRAVE
                    && on_field
                    && self.card_capable_send_to(
                        super::restrict::Dest::Extra,
                        id,
                        player.id(),
                        reason,
                        reason_effect,
                    )
                {
                    location = crate::field::EXTRA;
                    self.cards[id.0 as usize].sendto.position = c::POS_FACEUP_DEFENSE as u32;
                }
                self.unplace_card(id);
            }
        }
        self.place_card_z(player, id, location, sequence, pzone)
    }

    /// The first `code` effect (`EFFECT_TOSS_*_REPLACE` / `_CHOOSE`) that can apply to the toss `evt`, with its player.
    /// The effects after it are not asked.
    fn toss_effect(
        &mut self,
        code: u64,
        evt: &crate::chain::TEvent,
    ) -> Option<(crate::ids::EffectId, u8)> {
        for e in self.field.effects.continuous.range(code as u32) {
            let player = self.effect_handler_player(e);
            if self.effect_is_activateable(e, player, evt, [false; 5]) {
                return Some((e, player));
            }
        }
        None
    }

    /// `MSG_TOSS_COIN` for the stored results, then the window in which the toss can be negated or redone.
    fn report_coins(&mut self, re: Option<crate::ids::EffectId>, rp: u8, player: u8, count: u8) {
        // (a toss made by the choosing effect's own operation can leave another number of results)
        let mut results = self.core.selection.coin_results.clone();
        results.resize(usize::from(count), false);
        emit!(self, |w| {
            w.u8(c::MSG_TOSS_COIN as u8).u8(player).u8(count);
            for r in &results {
                w.u8(u8::from(*r));
            }
        });
        self.raise_event(
            None,
            c::EVENT_TOSS_COIN_NEGATE as u32,
            re,
            0,
            rp,
            player,
            u32::from(count),
        );
        self.process_instant_event();
    }

    /// `MSG_TOSS_DICE` for the stored results (one per player who rolls), then the window in which the roll can be
    /// negated or redone.
    fn report_dice(
        &mut self,
        re: Option<crate::ids::EffectId>,
        rp: u8,
        player: u8,
        count1: u8,
        value: u32,
    ) {
        // (a roll made by the choosing effect's own operation can leave another number of results)
        let mut results = self.core.selection.dice_results.clone();
        results.resize(usize::from(count1) + (value >> 16) as usize, 0);
        let (first, second) = results.split_at(usize::from(count1));
        emit!(self, |w| {
            w.u8(c::MSG_TOSS_DICE as u8).u8(player).u8(count1);
            for r in first {
                w.u8(*r);
            }
        });
        if !second.is_empty() {
            emit!(self, |w| {
                w.u8(c::MSG_TOSS_DICE as u8)
                    .u8(1 - player)
                    .u8(second.len() as u8);
                for r in second {
                    w.u8(*r);
                }
            });
        }
        self.raise_event(
            None,
            c::EVENT_TOSS_DICE_NEGATE as u32,
            re,
            0,
            rp,
            player,
            value,
        );
        self.process_instant_event();
    }

    /// Upstream: `field::process(Processors::TossCoin&)`.
    pub(super) fn toss_coin(
        &mut self,
        re: Option<crate::ids::EffectId>,
        rp: u8,
        player: u8,
        count: u8,
        step: TossStep,
    ) -> Flow {
        match step {
            TossStep::Toss => {
                let evt = crate::chain::TEvent {
                    event_player: player,
                    event_value: u32::from(count),
                    reason_effect: re,
                    reason_player: rp,
                    ..Default::default()
                };
                self.core.selection.coin_results.clear();
                // the effect's operation sets the results (`Duel.SetCoinResult`), which must be there to be set
                if let Some((e, p)) = self.toss_effect(c::EFFECT_TOSS_COIN_REPLACE, &evt) {
                    self.core.selection.coin_results = vec![false; usize::from(count)];
                    self.solve_continuous_effect(p, e, evt);
                    return Flow::Done;
                }
                if let Some((e, p)) = self.toss_effect(c::EFFECT_TOSS_COIN_CHOOSE, &evt) {
                    self.core.selection.coin_results = vec![false; usize::from(count)];
                    self.solve_continuous_effect(p, e, evt);
                    return Flow::goto(TossStep::Chosen);
                }
                for _ in 0..count {
                    let heads = self.rng.next_in_range(0, 1) != 0;
                    self.core.selection.coin_results.push(heads);
                }
                self.report_coins(re, rp, player, count);
                Flow::Next
            }
            TossStep::Settle => {
                let heads = self
                    .core
                    .selection
                    .coin_results
                    .iter()
                    .filter(|r| **r)
                    .count() as u32;
                let tails = self.core.selection.coin_results.len() as u32 - heads;
                self.raise_event(
                    None,
                    c::EVENT_TOSS_COIN as u32,
                    re,
                    0,
                    rp,
                    player,
                    (tails << 16) | (heads << 8) | u32::from(count),
                );
                self.process_instant_event();
                Flow::Done
            }
            TossStep::Chosen => {
                self.report_coins(re, rp, player, count);
                Flow::goto(TossStep::Settle)
            }
        }
    }

    /// Upstream: `field::process(Processors::TossDice&)`.
    pub(super) fn toss_dice(
        &mut self,
        re: Option<crate::ids::EffectId>,
        rp: u8,
        player: u8,
        count1: u8,
        count2: u8,
        step: TossStep,
    ) -> Flow {
        let value = u32::from(count1) + (u32::from(count2) << 16);
        let count = usize::from(count1) + usize::from(count2);
        match step {
            TossStep::Toss => {
                let evt = crate::chain::TEvent {
                    event_player: player,
                    event_value: value,
                    reason_effect: re,
                    reason_player: rp,
                    ..Default::default()
                };
                self.core.selection.dice_results.clear();
                if let Some((e, p)) = self.toss_effect(c::EFFECT_TOSS_DICE_REPLACE, &evt) {
                    self.core.selection.dice_results = vec![0; count];
                    self.solve_continuous_effect(p, e, evt);
                    return Flow::Done;
                }
                if let Some((e, p)) = self.toss_effect(c::EFFECT_TOSS_DICE_CHOOSE, &evt) {
                    self.core.selection.dice_results = vec![0; count];
                    self.solve_continuous_effect(p, e, evt);
                    return Flow::goto(TossStep::Chosen);
                }
                for _ in 0..count {
                    let pips = self.rng.next_in_range(1, 6) as u8;
                    self.core.selection.dice_results.push(pips);
                }
                self.report_dice(re, rp, player, count1, value);
                Flow::Next
            }
            TossStep::Settle => {
                self.raise_event(None, c::EVENT_TOSS_DICE as u32, re, 0, rp, player, value);
                self.process_instant_event();
                Flow::Done
            }
            TossStep::Chosen => {
                self.report_dice(re, rp, player, count1, value);
                Flow::goto(TossStep::Settle)
            }
        }
    }

    /// Upstream: `field::process(Processors::AnnounceRace&)` and `AnnounceAttribute&`.
    pub(super) fn announce_mask(
        &mut self,
        player: Player,
        count: u8,
        available: u64,
        attribute: bool,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if count == 0 {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            emit!(self, |w| {
                if attribute {
                    w.u8(c::MSG_ANNOUNCE_ATTRIB as u8)
                        .u8(player.id())
                        .u8(count)
                        .u32(available as u32);
                } else {
                    w.u8(c::MSG_ANNOUNCE_RACE as u8)
                        .u8(player.id())
                        .u8(count)
                        .u64(available);
                }
            });
            return Flow::Next;
        }
        // `returns.at<uint64_t>(0)` / `at<uint32_t>(0)`: zero when the response is shorter than the type
        let selected = if attribute {
            self.returns
                .first_chunk::<4>()
                .map_or(0, |b| u64::from(u32::from_le_bytes(*b)))
        } else {
            self.returns
                .first_chunk::<8>()
                .map_or(0, |b| u64::from_le_bytes(*b))
        };
        if selected & !available != 0 || selected.count_ones() != u32::from(count) {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        emit!(self, |w| {
            w.u8(c::MSG_HINT as u8)
                .u8(if attribute {
                    c::HINT_ATTRIB
                } else {
                    c::HINT_RACE
                } as u8)
                .u8(player.id())
                .u64(selected);
        });
        Flow::Done
    }

    /// Upstream: `field::process(Processors::XyzOverlay&)`. Equips on the materials and the
    /// deck-top message for `GLOBALFLAG_DECK_REVERSE_CHECK` are not modelled.
    /// Upstream: `field::process(Processors::AttackDisable&)`.
    pub(super) fn attack_disable(&mut self, stage: Stage) -> Flow {
        match stage {
            Stage::Run => {
                let re = self.core.reason_effect;
                let ok = self.core.battle.effect_damage_step == 0
                    && self.core.battle.attacker.is_some_and(|a| {
                        let k = &self.cards[a.0 as usize];
                        k.fieldid_r == self.core.battle.pre_field[0] && k.location == MZONE
                    });
                let attacker = self.core.battle.attacker;
                let ok = ok
                    && attacker.is_some_and(|a| {
                        self.card_is_capable_attack(a)
                            && self.card_is_affected_by(a, re)
                            && self
                                .card_is_affected_by_effect(a, c::EFFECT_UNSTOPPABLE_ATTACK as u32)
                                .is_none()
                    });
                if !ok {
                    self.set_returns_i32(0);
                    return Flow::Done;
                }
                let a = attacker.expect("checked");
                // upstream's marker effect has no owner (`new_effect` leaves it null), so a disabled attacker keeps it: `is_available`
                // only drops an effect whose owner is its handler
                let mut fx = crate::script::effect::EffectData::new(None, self.core.reason_player);
                fx.kind = c::EFFECT_TYPE_SINGLE as u16;
                fx.code = c::EFFECT_ATTACK_DISABLED as u32;
                self.effects.push(fx);
                self.register_pushed_effect();
                let id = crate::ids::EffectId(
                    u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
                );
                self.card_add_effect(a, id)
                    .expect("the attack-disabled marker is always registrable");
                self.cards[a.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                let rp = self.core.reason_player;
                self.raise_event(
                    Some(a),
                    c::EVENT_ATTACK_DISABLED as u32,
                    re,
                    0,
                    rp,
                    crate::chain::PLAYER_NONE,
                    0,
                );
                self.process_instant_event();
                Flow::Next
            }
            Stage::Settle => {
                self.set_returns_i32(1);
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::Equip&)`. Cards that are already equipped and are
    /// re-equipped, and equips that later leave play, rely on the unequip paths asserted elsewhere.
    pub(super) fn equip(
        &mut self,
        equip_player: u8,
        equip_card: CardId,
        target: CardId,
        faceup: bool,
        is_step: bool,
        state: EquipStep,
    ) -> Flow {
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        match state {
            EquipStep::Check => {
                self.set_returns_i32(0);
                if !self.card_is_affected_by(equip_card, re) || equip_card == target {
                    return Flow::Done;
                }
                let mut to_grave = false;
                let t = &self.cards[target.0 as usize];
                if t.location != MZONE || t.position & c::POS_FACEDOWN as u32 != 0 {
                    if self.field.is_flag(c::DUEL_EQUIP_NOT_SENT_IF_MISSING_TARGET)
                        && self.cards[equip_card.0 as usize].location == MZONE
                    {
                        return Flow::Done;
                    }
                    to_grave = true;
                }
                if self.cards[equip_card.0 as usize].location != SZONE {
                    self.refresh_location_info_instant();
                    let (count, _) = self.useable_count_other(
                        Some(equip_card),
                        equip_player,
                        SZONE,
                        equip_player,
                        crate::zones::LOCATION_REASON_TOFIELD,
                        0xff,
                    );
                    if count <= 0 {
                        to_grave = true;
                    }
                }
                if to_grave {
                    if u64::from(self.cards[equip_card.0 as usize].location) != c::LOCATION_GRAVE {
                        self.send_to_grave(vec![equip_card], c::REASON_RULE as u32, None, None);
                    }
                    return Flow::goto(EquipStep::Fail);
                }
                if let Some(old) = self.cards[equip_card.0 as usize].equiping_target {
                    self.cards[equip_card.0 as usize]
                        .target_cards
                        .retain(|&x| x != old);
                    self.cards[old.0 as usize]
                        .target_owner
                        .retain(|&x| x != equip_card);
                    self.card_unequip(equip_card);
                    self.card_enable_field_effect(equip_card, false);
                    return Flow::Next;
                }
                if self.cards[equip_card.0 as usize].location == SZONE {
                    if faceup
                        && self.cards[equip_card.0 as usize].position & c::POS_FACEDOWN as u32 != 0
                    {
                        self.change_position_one(
                            equip_card,
                            c::POS_FACEUP as u32,
                            equip_player,
                            false,
                        );
                    }
                    return Flow::Next;
                }
                self.card_enable_field_effect(equip_card, false);
                self.cards[equip_card.0 as usize].reason_player = equip_player;
                let up = faceup
                    || self.cards[equip_card.0 as usize].position & c::POS_FACEUP as u32 != 0;
                let pl = Player::from_id(equip_player).expect("a player");
                self.move_to_field(
                    equip_card,
                    pl,
                    pl,
                    SZONE,
                    if up {
                        c::POS_FACEUP as u32
                    } else {
                        c::POS_FACEDOWN as u32
                    },
                    false,
                    0xff,
                );
                Flow::Next
            }
            EquipStep::Equip => {
                self.card_equip(equip_card, target, true);
                if u64::from(self.cards[equip_card.0 as usize].data.card_type) & c::TYPE_EQUIP == 0
                {
                    let data = u64::from(self.cards[equip_card.0 as usize].data.card_type);
                    let (code, value) =
                        if u64::from(self.card_get_type(equip_card)) & c::TYPE_TRAP != 0 {
                            (c::EFFECT_ADD_TYPE, c::TYPE_EQUIP)
                        } else if data & c::TYPE_UNION != 0 {
                            (
                                c::EFFECT_CHANGE_TYPE,
                                c::TYPE_EQUIP + c::TYPE_SPELL + c::TYPE_UNION,
                            )
                        } else if data & c::TYPE_TOKEN != 0 {
                            (
                                c::EFFECT_CHANGE_TYPE,
                                c::TYPE_EQUIP + c::TYPE_SPELL + c::TYPE_TOKEN,
                            )
                        } else {
                            (c::EFFECT_CHANGE_TYPE, c::TYPE_EQUIP + c::TYPE_SPELL)
                        };
                    let mut fx = crate::script::effect::EffectData::new(
                        Some(equip_card),
                        self.core.reason_player,
                    );
                    fx.kind = c::EFFECT_TYPE_SINGLE as u16;
                    fx.code = code as u32;
                    fx.value = value as i32;
                    fx.flag[0] = 0x400;
                    fx.reset_flag = (c::RESET_EVENT + 0x17e_0000) as u32;
                    self.effects.push(fx);
                    self.register_pushed_effect();
                    let id = crate::ids::EffectId(
                        u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
                    );
                    self.card_add_effect(equip_card, id)
                        .expect("the equip type effect is always registrable");
                }
                {
                    let t = &mut self.cards[equip_card.0 as usize].target_cards;
                    if let Err(at) = t.binary_search(&target) {
                        t.insert(at, target);
                    }
                    let o = &mut self.cards[target.0 as usize].target_owner;
                    if let Err(at) = o.binary_search(&equip_card) {
                        o.insert(at, equip_card);
                    }
                }
                if is_step {
                    if !self.core.summoning.equiping_cards.contains(&equip_card) {
                        self.core.summoning.equiping_cards.push(equip_card);
                        self.core.summoning.equiping_cards.sort_unstable();
                    }
                    self.set_returns_i32(1);
                    return Flow::Done;
                }
                if self.cards[equip_card.0 as usize].position & c::POS_FACEUP as u32 != 0 {
                    self.card_enable_field_effect(equip_card, true);
                }
                self.adjust_disable_check_list();
                self.raise_single_event(
                    target,
                    Some(vec![equip_card]),
                    c::EVENT_EQUIP as u32,
                    re,
                    0,
                    rp,
                    crate::chain::PLAYER_NONE,
                    0,
                );
                self.raise_event_cards(
                    Some(vec![equip_card]),
                    c::EVENT_EQUIP as u32,
                    re,
                    0,
                    rp,
                    crate::chain::PLAYER_NONE,
                    0,
                );
                let k = &self.cards[target.0 as usize];
                let ctl = k
                    .overlay_target
                    .map_or(k.controller, |h| self.cards[h.0 as usize].controller);
                if let Some(p) = ctl {
                    self.core.hint_timing[usize::from(p.id())] |= super::timing::EQUIP;
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            EquipStep::Succeed => {
                self.set_returns_i32(1);
                Flow::Done
            }
            EquipStep::Fail => {
                self.set_returns_i32(0);
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::RemoveOverlay&)`, with the `EFFECT_OVERLAY_REMOVE_REPLACE` offer of steps 0 and 1.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn remove_overlay(
        &mut self,
        reason: u32,
        group: &Option<Vec<CardId>>,
        rplayer: u8,
        own: bool,
        oppo: bool,
        min: u16,
        max: u16,
        used_replace: &mut bool,
        replaced: &mut i32,
        state: RemoveOverlayStep,
    ) -> Flow {
        match state {
            RemoveOverlayStep::Plan => {
                self.core.selection.select_options.clear();
                self.core.selection.select_effects_opt.clear();
                if self
                    .overlay_cards_of(rplayer, own, oppo, group.clone())
                    .len()
                    >= usize::from(min)
                {
                    self.core.selection.select_options.push(12);
                    self.core.selection.select_effects_opt.push(None);
                }
                let evt = crate::chain::TEvent {
                    event_cards: None,
                    event_player: rplayer,
                    event_value: u32::from(min),
                    reason,
                    reason_effect: self.core.reason_effect,
                    reason_player: rplayer,
                    ..Default::default()
                };
                for peff in
                    self.activateable_replace_effects(c::EFFECT_OVERLAY_REMOVE_REPLACE as u32, &evt)
                {
                    self.core
                        .selection
                        .select_options
                        .push(self.effects[peff.0 as usize].description);
                    self.core.selection.select_effects_opt.push(Some(peff));
                }
                self.set_returns_i32(0);
                if self.core.selection.select_options.is_empty() {
                    return Flow::Done;
                }
                let player = Player::from_id(rplayer).expect("player");
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else if self.core.selection.select_effects_opt[0].is_none()
                    && self.core.selection.select_effects_opt.len() == 2
                {
                    let card = self
                        .effect_get_handler(
                            self.core.selection.select_effects_opt[1].expect("an effect"),
                        )
                        .expect("a replace effect has a handler");
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player,
                        description: 219,
                        card,
                    });
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            RemoveOverlayStep::Pick => {
                let pick = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                if let Some(Some(peff)) = self.core.selection.select_effects_opt.get(pick).copied()
                {
                    let evt = crate::chain::TEvent {
                        event_cards: None,
                        event_player: rplayer,
                        event_value: u32::from(min) + (u32::from(max) << 16),
                        reason,
                        reason_effect: self.core.reason_effect,
                        reason_player: rplayer,
                        ..Default::default()
                    };
                    self.solve_continuous_effect(rplayer, peff, evt);
                    *used_replace = true;
                }
                Flow::Next
            }
            RemoveOverlayStep::Choose => {
                let (mut min, mut max) = (min, max);
                let mut cancelable = false;
                if *used_replace {
                    let replace_count = self.returns_i32();
                    if replace_count >= i32::from(max) {
                        return Flow::Done;
                    }
                    min = min.wrapping_sub(replace_count as u16);
                    max = max.wrapping_sub(replace_count as u16);
                    if min == 0 {
                        cancelable = true;
                    }
                    *replaced = replace_count;
                }
                self.core.selection.select_cards =
                    self.overlay_cards_of(rplayer, own, oppo, group.clone());
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(rplayer)
                        .u64(519);
                });
                self.proc.emplace(Unit::SelectCard {
                    player: Player::from_id(rplayer).expect("player"),
                    cancelable,
                    min: min as u8,
                    max: max as u8,
                });
                Flow::Next
            }
            RemoveOverlayStep::Send => {
                let cards = self.return_cards.list.clone();
                let effect = self.core.reason_effect;
                self.send_to_grave_by(cards, effect, reason, Player::from_id(rplayer), None);
                Flow::Next
            }
            RemoveOverlayStep::Report => {
                let n = self.returns_i32() + *replaced;
                self.set_returns_i32(n);
                Flow::Done
            }
            RemoveOverlayStep::Finish => Flow::Done,
        }
    }

    pub(super) fn xyz_overlay(
        &mut self,
        target: CardId,
        materials: &[CardId],
        send_to_grave: bool,
        state: XyzOverlayStep,
    ) -> Flow {
        match state {
            XyzOverlayStep::Detach => {
                for &m in materials {
                    if self.cards[m.0 as usize].overlay_target.is_none() {
                        self.card_enable_field_effect(m, false);
                    }
                }
                if !send_to_grave {
                    return Flow::Next;
                }
                let mut to_grave: Vec<CardId> = materials
                    .iter()
                    .flat_map(|m| self.cards[m.0 as usize].xyz_materials.clone())
                    .collect();
                to_grave.sort_unstable();
                to_grave.dedup();
                self.send_to_grave(
                    to_grave,
                    (c::REASON_RULE | c::REASON_LOST_TARGET) as u32,
                    None,
                    None,
                );
                Flow::Next
            }
            XyzOverlayStep::Attach => {
                let mut cv: Vec<CardId> = materials
                    .iter()
                    .copied()
                    .filter(|m| self.cards[m.0 as usize].overlay_target != Some(target))
                    .collect();
                if !send_to_grave {
                    let prev = cv.len();
                    for &m in materials {
                        let inner = self.cards[m.0 as usize].xyz_materials.clone();
                        for (i, x) in inner.into_iter().enumerate() {
                            cv.insert(i, x);
                        }
                    }
                    let inserted = cv.len() - prev;
                    if inserted >= 2 {
                        let mut head = cv[..inserted - 1].to_vec();
                        head.sort_by(|&a, &b| self.card_operation_less(a, b));
                        cv.splice(..inserted - 1, head);
                    }
                    if prev >= 2 {
                        let mut tail = cv[inserted..].to_vec();
                        tail.sort_by(|&a, &b| self.card_operation_less(a, b));
                        cv.splice(inserted.., tail);
                    }
                }
                let mut from_grave = Vec::new();
                let mut des: Vec<CardId> = Vec::new();
                let (re, rp) = (self.core.reason_effect, self.core.reason_player);
                let prev_size = [
                    self.field.players[0].main.len(),
                    self.field.players[1].main.len(),
                ];
                let mut decktop_msg = [false; 2];
                if self.core.adjust.deck_reverse_check {
                    for p in 0..2 {
                        if let Some(&top) = self.field.players[p].main.last() {
                            decktop_msg[p] = materials.contains(&top);
                        }
                    }
                }
                let decktop_at = self.out.len();
                // upstream creates (and so numbers) these messages here, before the moves
                for _ in 0..decktop_msg.iter().filter(|&&m| m).count() {
                    self.report_stat_changes();
                    self.msg_serial += 1;
                }
                for id in cv {
                    self.cards[id.0 as usize].reason = (c::REASON_XYZ | c::REASON_MATERIAL) as u32;
                    self.card_reset(
                        id,
                        (c::RESET_LEAVE | c::RESET_OVERLAY) as u32,
                        c::RESET_EVENT as u32,
                    );
                    if self.cards[id.0 as usize].equiping_target.is_some() {
                        self.card_unequip(id);
                    }
                    for e in self.cards[id.0 as usize].equiping_cards.clone() {
                        des.push(e);
                        self.card_unequip(e);
                    }
                    self.card_clear_card_target(id);
                    let before = self.cards[id.0 as usize].clone();
                    self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                    if let Some(holder) = before.overlay_target {
                        self.card_xyz_remove(holder, id);
                    } else {
                        self.unplace_card(id);
                        self.add_to_disable_check_list(id);
                        if u64::from(self.cards[id.0 as usize].previous.location)
                            == c::LOCATION_GRAVE
                        {
                            from_grave.push(id);
                            self.raise_single_event(
                                id,
                                None,
                                c::EVENT_LEAVE_GRAVE as u32,
                                re,
                                0,
                                rp,
                                0,
                                0,
                            );
                        }
                    }
                    self.card_xyz_add(target, id);
                    let after = self.cards[id.0 as usize].clone();
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                        before.write_info_location(w);
                        after.write_info_location(w);
                        w.u32(after.reason);
                    });
                }
                if decktop_msg[0] || decktop_msg[1] {
                    // upstream creates `MSG_DECK_TOP` before the moves and fills it afterwards (empty when the top is not visible)
                    let mut frames = Vec::new();
                    for p in 0..2usize {
                        if !decktop_msg[p] {
                            continue;
                        }
                        let Some(&ptop) = self.field.players[p].main.last() else {
                            continue;
                        };
                        if !self.core.adjust.deck_reversed
                            && self.cards[ptop.0 as usize].position != c::POS_FACEUP_DEFENSE as u32
                        {
                            continue;
                        }
                        let (code, position) = (
                            self.cards[ptop.0 as usize].data.code,
                            self.cards[ptop.0 as usize].position,
                        );
                        let taken = (prev_size[p] - self.field.players[p].main.len()) as u32;
                        emit(&mut frames, |w| {
                            w.u8(c::MSG_DECK_TOP as u8)
                                .u8(p as u8)
                                .u32(taken)
                                .u32(code)
                                .u32(position);
                        });
                    }
                    self.out.splice(decktop_at..decktop_at, frames);
                }
                if !from_grave.is_empty() {
                    self.raise_event_cards(
                        Some(from_grave),
                        c::EVENT_LEAVE_GRAVE as u32,
                        re,
                        0,
                        rp,
                        0,
                        0,
                    );
                    self.process_single_event();
                    self.process_instant_event();
                }
                if des.is_empty() {
                    self.adjust_instant();
                } else {
                    des.sort_unstable();
                    des.dedup();
                    self.destroy_cards(
                        des,
                        None,
                        (c::REASON_LOST_TARGET | c::REASON_RULE) as u32,
                        crate::chain::PLAYER_NONE,
                        0,
                    );
                }
                if u64::from(self.cards[target.0 as usize].location) & c::LOCATION_ONFIELD != 0 {
                    self.adjust_all();
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SelectRelease&)` over `core.selection.release_cards`, `release_cards_ex` (always released)
    /// and `release_cards_ex_oneof` (at most one; its `EFFECT_EXTRA_RELEASE_NONSUM` effect is reserved in `dec_count_reserve`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_release(
        &mut self,
        player: Player,
        cancelable: bool,
        min: u16,
        max: u16,
        check_field: bool,
        to_check: Option<CardId>,
        toplayer: u8,
        zone: u32,
        must: &mut Option<Vec<CardId>>,
        extra_release_nonsum_effect: &mut Option<crate::ids::EffectId>,
        state: SelectReleaseStep,
    ) -> Flow {
        let hint = |this: &mut Self| {
            emit!(this, |w| {
                w.u8(c::MSG_HINT as u8)
                    .u8(c::HINT_SELECTMSG as u8)
                    .u8(player.id())
                    .u64(500);
            });
        };
        match state {
            SelectReleaseStep::Plan => {
                if check_field {
                    let reason = crate::zones::LOCATION_REASON_TOFIELD;
                    let zone = zone
                        & 0x1f
                        & self.forced_zones(
                            to_check,
                            toplayer,
                            c::LOCATION_MZONE as u8,
                            player.id(),
                            reason,
                        );
                    let ct = self.release_useable_count(to_check, toplayer, player.id(), zone);
                    if ct < i32::from(min) {
                        *must = Some(
                            self.core
                                .selection
                                .release_cards
                                .iter()
                                .copied()
                                .filter(|id| {
                                    let k = &self.cards[id.0 as usize];
                                    u64::from(k.location) == c::LOCATION_MZONE
                                        && k.controller.is_some_and(|q| q.id() == toplayer)
                                        && (zone >> k.sequence) & 1 != 0
                                })
                                .collect(),
                        );
                    }
                }
                self.core.selection.operated_set.clear();
                self.return_cards = crate::processor::ReturnCards::default();
                let (nrel, nex, noneof) = (
                    self.core.selection.release_cards.len(),
                    self.core.selection.release_cards_ex.len(),
                    self.core.selection.release_cards_ex_oneof.len(),
                );
                let allminimum = noneof <= 1 && nex + nrel + noneof == usize::from(min);
                let allmust = nex >= usize::from(max) || nrel + noneof == 0;
                let onlyself = nex + noneof == 0;
                if (!allminimum && !allmust && !onlyself) || must.is_some() {
                    return Flow::goto(SelectReleaseStep::Confirm);
                }
                let mut sel = self.core.selection.release_cards_ex.clone();
                let mut smin = min;
                if nex < usize::from(max) {
                    // upstream inserts each list at the front: one-of cards, then the ordinary cards, then the extra-release cards
                    let mut v = self.core.selection.release_cards_ex_oneof.clone();
                    v.extend(self.core.selection.release_cards.iter().copied());
                    v.extend(sel);
                    sel = v;
                }
                if allmust {
                    smin = nex as u16;
                }
                self.core.selection.select_cards = sel;
                hint(self);
                self.proc.emplace(Unit::SelectCard {
                    player,
                    cancelable,
                    min: smin as u8,
                    max: max as u8,
                });
                Flow::Next
            }
            SelectReleaseStep::Choose => {
                if self.return_cards.canceled {
                    return Flow::Done;
                }
                let count = self.return_cards.list.len();
                self.core.selection.operated_set = self.return_cards.list.clone();
                self.core.selection.operated_set.sort_unstable();
                self.core.selection.operated_set.dedup();
                if usize::from(min) > count {
                    self.return_cards = crate::processor::ReturnCards::default();
                    self.return_cards.canceled = true;
                } else if let Some(&first) = self.core.selection.release_cards_ex_oneof.first() {
                    if let Some(e) = self
                        .card_is_affected_by_effect(first, c::EFFECT_EXTRA_RELEASE_NONSUM as u32)
                    {
                        self.core.selection.dec_count_reserve.push(e);
                    }
                }
                Flow::Done
            }
            SelectReleaseStep::Confirm => {
                let must_set = must.clone().unwrap_or_default();
                self.core.selection.unselect_cards = self.core.selection.operated_set.clone();
                let mut finishable = self.core.selection.operated_set.len() >= usize::from(min);
                let mut must_chosen = must.is_none();
                let mut to_select = 0i32;
                for id in &self.core.selection.release_cards_ex {
                    if !self.core.selection.operated_set.contains(id) {
                        finishable = false;
                        to_select += 1;
                    }
                }
                if !must_chosen
                    && self
                        .core
                        .selection
                        .operated_set
                        .iter()
                        .any(|id| must_set.contains(id))
                {
                    must_chosen = true;
                }
                let mut curmax = i32::from(max) - self.core.selection.operated_set.len() as i32;
                if !must_chosen {
                    curmax -= 1;
                }
                curmax -= to_select;
                finishable = finishable && must_chosen;
                let mut diff: Vec<CardId> = self.core.selection.release_cards_ex.clone();
                if curmax <= 0 {
                    if !must_chosen {
                        if curmax == 0 {
                            diff.extend(must_set.iter().copied());
                        } else {
                            diff = must_set.clone();
                        }
                    }
                } else {
                    diff.extend(self.core.selection.release_cards.iter().copied());
                    if extra_release_nonsum_effect.is_none() {
                        diff.extend(self.core.selection.release_cards_ex_oneof.iter().copied());
                    }
                }
                diff.sort_unstable();
                self.core.selection.select_cards = diff
                    .into_iter()
                    .filter(|id| !self.core.selection.unselect_cards.contains(id))
                    .collect();
                hint(self);
                self.proc.emplace(Unit::SelectUnselectCard {
                    player,
                    cancelable: finishable || self.core.selection.operated_set.is_empty(),
                    min,
                    max,
                    finishable,
                });
                Flow::Next
            }
            SelectReleaseStep::Settle => {
                let operated = self.core.selection.operated_set.len();
                if self.return_cards.canceled && (operated == 0 || operated >= usize::from(min)) {
                    if let Some(e) = *extra_release_nonsum_effect {
                        self.core.selection.dec_count_reserve.push(e);
                    }
                    self.return_cards.list = self.core.selection.operated_set.clone();
                    if operated > 0 {
                        self.return_cards.canceled = false;
                    }
                    return Flow::Done;
                }
                let pick = self.return_cards.list[0];
                let in_oneof = self.core.selection.release_cards_ex_oneof.contains(&pick);
                if let Some(at) = self
                    .core
                    .selection
                    .operated_set
                    .iter()
                    .position(|&x| x == pick)
                {
                    self.core.selection.operated_set.remove(at);
                    if in_oneof {
                        *extra_release_nonsum_effect = None;
                    }
                } else {
                    self.core.selection.operated_set.push(pick);
                    self.core.selection.operated_set.sort_unstable();
                    if in_oneof {
                        *extra_release_nonsum_effect = self.card_is_affected_by_effect(
                            pick,
                            c::EFFECT_EXTRA_RELEASE_NONSUM as u32,
                        );
                    }
                }
                if self.core.selection.operated_set.len() == usize::from(max) {
                    self.return_cards.list = self.core.selection.operated_set.clone();
                    if let Some(e) = *extra_release_nonsum_effect {
                        self.core.selection.dec_count_reserve.push(e);
                    }
                    return Flow::Done;
                }
                Flow::goto(SelectReleaseStep::Confirm)
            }
        }
    }

    /// Upstream: `field::process(Processors::AnnounceCard&)`.
    pub(super) fn announce_card(&mut self, player: Player, state: PromptState) -> Flow {
        if state == PromptState::Ask {
            let options = self.core.selection.select_options.clone();
            emit!(self, |w| {
                w.u8(c::MSG_ANNOUNCE_CARD as u8)
                    .u8(player.id())
                    .u8(options.len() as u8);
                for o in &options {
                    w.u64(*o);
                }
            });
            return Flow::Next;
        }
        let code = self.returns_i32() as u32;
        let data = if code == 0 {
            crate::api::CardData::default()
        } else {
            self.host.card_data(code).unwrap_or_default()
        };
        if data.code == 0 || !is_declarable(&data, &self.core.selection.select_options) {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        emit!(self, |w| {
            w.u8(c::MSG_HINT as u8)
                .u8(c::HINT_CODE as u8)
                .u8(player.id())
                .u64(u64::from(code));
        });
        Flow::Done
    }

    /// Upstream: `field::process(Processors::AnnounceNumber&)`.
    pub(super) fn announce_number(&mut self, player: Player, state: PromptState) -> Flow {
        if state == PromptState::Ask {
            let options = self.core.selection.select_options.clone();
            emit!(self, |w| {
                w.u8(c::MSG_ANNOUNCE_NUMBER as u8)
                    .u8(player.id())
                    .u8(options.len() as u8);
                for o in &options {
                    w.u64(*o);
                }
            });
            return Flow::Next;
        }
        let ret = self.returns_i32();
        if ret < 0 || ret as usize >= self.core.selection.select_options.len() {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        let chosen = self.core.selection.select_options[ret as usize];
        emit!(self, |w| {
            w.u8(c::MSG_HINT as u8)
                .u8(c::HINT_NUMBER as u8)
                .u8(player.id())
                .u64(chosen);
        });
        Flow::Done
    }

    /// Upstream: `field::process(Processors::RockPaperScissors&)`.
    pub(super) fn rock_paper_scissors(
        &mut self,
        repeat: bool,
        hand0: &mut u8,
        asking: &mut Player,
        state: RpsState,
    ) -> Flow {
        let valid = |d: &Self| (1..=3).contains(&d.returns_i32());
        match state {
            RpsState::AskFirst => {
                *asking = Player::One;
                emit!(self, |w| {
                    w.u8(c::MSG_ROCK_PAPER_SCISSORS as u8).u8(0);
                });
                Flow::Next
            }
            RpsState::TakeFirst => {
                if !valid(self) {
                    emit!(self, |w| {
                        w.u8(c::MSG_RETRY as u8);
                    });
                    return Flow::Jump(0);
                }
                *hand0 = self.returns_i32() as u8;
                *asking = Player::Two;
                emit!(self, |w| {
                    w.u8(c::MSG_ROCK_PAPER_SCISSORS as u8).u8(1);
                });
                Flow::Next
            }
            RpsState::TakeSecond => {
                if !valid(self) {
                    emit!(self, |w| {
                        w.u8(c::MSG_RETRY as u8);
                    });
                    return Flow::Jump(1);
                }
                let (h0, h1) = (*hand0, self.returns_i32() as u8);
                emit!(self, |w| {
                    w.u8(c::MSG_HAND_RES as u8).u8(h0 + (h1 << 2));
                });
                if h0 == h1 {
                    if repeat {
                        *asking = Player::One;
                        emit!(self, |w| {
                            w.u8(c::MSG_ROCK_PAPER_SCISSORS as u8).u8(0);
                        });
                        return Flow::Jump(0);
                    }
                    self.set_returns_i32(i32::from(crate::chain::PLAYER_NONE));
                } else if (h0 == 1 && h1 == 2) || (h0 == 2 && h1 == 3) || (h0 == 3 && h1 == 1) {
                    self.set_returns_i32(1);
                } else {
                    self.set_returns_i32(0);
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SortCard&)`.
    pub(super) fn sort_card(&mut self, player: Player, is_chain: bool, state: PromptState) -> Flow {
        if state == PromptState::Ask {
            self.returns.clear();
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                self.set_returns_byte(0, 0xff);
                return Flow::Done;
            }
            if self.core.selection.select_cards.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            let cards: Vec<CardId> = self.core.selection.select_cards.clone();
            emit!(self, |w| {
                w.u8(if is_chain {
                    c::MSG_SORT_CHAIN
                } else {
                    c::MSG_SORT_CARD
                } as u8)
                    .u8(player.id())
                    .u32(cards.len() as u32);
                for id in &cards {
                    let k = &self.cards[id.0 as usize];
                    w.u32(k.data.code)
                        .u8(k.controller.map_or(2, Player::id))
                        .u32(u32::from(k.location))
                        .u32(k.sequence);
                }
            });
            return Flow::Next;
        }
        if self.returns_byte(0) as i8 == -1 {
            return Flow::Done;
        }
        let m = self.core.selection.select_cards.len();
        let mut seen = vec![false; m];
        for i in 0..m {
            let v = self.returns_byte(i) as i8;
            if v < 0 || v as usize >= m || seen[v as usize] {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            seen[v as usize] = true;
        }
        Flow::Done
    }

    /// The exchange `tag_swap` and `next_player` share: the player's deck, hand and Extra Deck trade places with the
    /// stored lists of duelist `idx`, field effects are cancelled and re-applied, and `MSG_TAG_SWAP` is sent.
    fn exchange_duelist(&mut self, player: u8, idx: usize) {
        let p = usize::from(player);
        for kind in 0..3 {
            let current: Vec<CardId> = match kind {
                0 => self.field.players[p].main.clone(),
                1 => self.field.players[p].hand.clone(),
                _ => self.field.players[p].extra.clone(),
            };
            for &id in &current {
                self.card_enable_field_effect(id, false);
                self.card_cancel_field_effect(id);
            }
            let pf = &mut self.field.players[p];
            match kind {
                0 => std::mem::swap(&mut pf.main, &mut pf.extra_lists_main[idx]),
                1 => std::mem::swap(&mut pf.hand, &mut pf.extra_lists_hand[idx]),
                _ => {
                    std::mem::swap(&mut pf.extra, &mut pf.extra_lists_extra[idx]);
                    std::mem::swap(&mut pf.extra_p_count, &mut pf.extra_extra_p_count[idx]);
                }
            }
            let new: Vec<CardId> = match kind {
                0 => self.field.players[p].main.clone(),
                1 => self.field.players[p].hand.clone(),
                _ => self.field.players[p].extra.clone(),
            };
            for &id in &new {
                self.card_apply_field_effect(id)
                    .expect("a deck card applies its field effects");
                self.card_enable_field_effect(id, true);
            }
        }
        let pf = &self.field.players[p];
        let (main_len, extra_len, extra_p, hand_len) = (
            pf.main.len() as u32,
            pf.extra.len() as u32,
            pf.extra_p_count,
            pf.hand.len() as u32,
        );
        let cards: Vec<(u32, u32)> = pf
            .hand
            .iter()
            .chain(pf.extra.iter())
            .map(|&id| {
                (
                    self.cards[id.0 as usize].data.code,
                    self.cards[id.0 as usize].position,
                )
            })
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_TAG_SWAP as u8)
                .u8(player)
                .u32(main_len)
                .u32(extra_len)
                .u32(extra_p)
                .u32(hand_len)
                .u32(0);
            for (code, pos) in cards {
                w.u32(code).u32(pos);
            }
        });
    }

    /// Upstream: `field::tag_swap`: the player's current team member swaps decks, hand and Extra Deck with the next one.
    pub(crate) fn tag_swap(&mut self, player: u8) {
        let p = usize::from(player);
        if self.field.players[p].extra_lists_main.is_empty() {
            return;
        }
        let idx = self.field.players[p].tag_index;
        self.exchange_duelist(player, idx);
        let pf = &mut self.field.players[p];
        pf.tag_index = (pf.tag_index + 1) % pf.extra_lists_main.len();
    }

    /// Upstream: `field::relay_check`: whether a replacement duelist is left (and the turn must end now).
    pub(crate) fn relay_check(&mut self, player: u8) -> bool {
        let pf = &mut self.field.players[usize::from(player)];
        if pf.exchanges >= pf.extra_lists_main.len() {
            return false;
        }
        pf.exchanges += 1;
        pf.recharge = true;
        self.core.battle.force_turn_end = true;
        true
    }

    /// Upstream: `field::next_player`: the replacement duelist (`exchanges - 1`) takes over and starts with full life points.
    pub(crate) fn next_player(&mut self, player: u8) {
        let p = usize::from(player);
        let idx = self.field.players[p].exchanges - 1;
        self.exchange_duelist(player, idx);
        let pf = &mut self.field.players[p];
        pf.lp = pf.start_lp;
        let start_lp = pf.start_lp as u32;
        emit!(self, |w| {
            w.u8(c::MSG_LPUPDATE as u8).u8(player).u32(start_lp);
        });
        self.field.players[p].recharge = false;
    }

    /// Upstream: `card::fusion_check` (`first_only`) and `card::fusion_filter_valid`: the `EFFECT_FUSION_MATERIAL` effects of
    /// the card whose condition accepts the materials.
    pub(crate) fn card_fusion_effects(
        &mut self,
        card: CardId,
        fusion: Option<crate::ids::GroupId>,
        forced: Option<crate::ids::GroupId>,
        chkf: u64,
        first_only: bool,
    ) -> Vec<crate::ids::EffectId> {
        use crate::effects::CArg;
        let list: Vec<crate::ids::EffectId> = self.cards[card.0 as usize]
            .effects
            .single
            .0
            .iter()
            .filter(|&&(code, _)| u64::from(code) == c::EFFECT_FUSION_MATERIAL)
            .map(|&(_, e)| e)
            .collect();
        let mut out = Vec::new();
        for e in list {
            let d = &self.effects[e.0 as usize];
            if d.condition == 0 || u64::from(d.code) != c::EFFECT_FUSION_MATERIAL {
                continue;
            }
            let cond = d.condition;
            let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
            self.core.reason_effect = Some(e);
            self.core.reason_player = self.effect_handler_player(e);
            let args = [
                CArg::Effect(Some(e)),
                CArg::Group(fusion),
                CArg::Group(forced),
                CArg::Int(chkf as i64),
                CArg::Effect(oreason),
            ];
            let ok = self.check_condition_args(cond, &args);
            self.core.reason_effect = oreason;
            self.core.reason_player = op;
            if ok {
                out.push(e);
                if first_only {
                    break;
                }
            }
        }
        out
    }

    /// Upstream: `field::process(Processors::SelectFusion&)`.
    pub(super) fn select_fusion(
        &mut self,
        player: Player,
        fusion: Option<crate::ids::GroupId>,
        chkf: u64,
        forced: Option<crate::ids::GroupId>,
        card: CardId,
        state: FusionState,
    ) -> Flow {
        match state {
            FusionState::Collect => {
                let eset = self.card_fusion_effects(card, fusion, forced, chkf, false);
                self.core.selection.select_effects.clear();
                self.core.selection.select_options.clear();
                if eset.is_empty() {
                    return Flow::Done;
                }
                for e in eset {
                    self.core.selection.select_effects.push(e);
                    self.core
                        .selection
                        .select_options
                        .push(self.effects[e.0 as usize].description);
                }
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption { player });
                }
                Flow::Next
            }
            FusionState::Run => {
                self.core.selection.fusion_materials.clear();
                let chosen = self.core.selection.select_effects[self.returns_i32() as usize];
                self.events.sub_solving_event.push(crate::chain::TEvent {
                    event_cards: fusion,
                    reason_effect: Some(chosen),
                    reason_player: player.id(),
                    ..Default::default()
                });
                self.core.proc_params = vec![
                    super::ProcParam::Group(forced),
                    super::ProcParam::Int(chkf as i64),
                    super::ProcParam::Effect(self.core.reason_effect),
                ];
                self.proc.emplace(Unit::ExecuteOperation {
                    effect: chosen,
                    player: player.id(),
                });
                Flow::Next
            }
            FusionState::Finish => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::SortChain&)`.
    pub(super) fn sort_chain(&mut self, player: Player, state: SortChainState) -> Flow {
        let is_turn_player = player == self.infos.turn_player;
        match state {
            SortChainState::Ask => {
                let chains = if is_turn_player {
                    self.core.chains.tpchain.clone()
                } else {
                    self.core.chains.ntpchain.clone()
                };
                self.core.selection.select_cards =
                    chains.into_iter().map(|e| self.handler_of(e)).collect();
                self.proc.emplace(Unit::SortCard {
                    player,
                    is_chain: true,
                });
                Flow::Next
            }
            SortChainState::Apply => {
                if self.returns_byte(0) as i8 == -1 {
                    return Flow::Done;
                }
                let chains = if is_turn_player {
                    &self.core.chains.tpchain
                } else {
                    &self.core.chains.ntpchain
                };
                let mut keyed: Vec<(i8, crate::ids::EffectId)> = chains
                    .iter()
                    .enumerate()
                    .map(|(i, &e)| (self.returns_byte(i) as i8, e))
                    .collect();
                keyed.sort_by_key(|&(k, _)| k);
                let sorted: Vec<_> = keyed.into_iter().map(|(_, e)| e).collect();
                if is_turn_player {
                    self.core.chains.tpchain = sorted;
                } else {
                    self.core.chains.ntpchain = sorted;
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SortDeck&)` (no `EFFECT_REVERSE_DECK`).
    pub(super) fn sort_deck(
        &mut self,
        sort_player: Player,
        target_player: Player,
        count: u16,
        bottom: bool,
        stage: Stage,
    ) -> Flow {
        let tp = usize::from(target_player.id());
        let len = self.field.players[tp].main.len();
        let count = usize::from(count).min(len);
        match stage {
            Stage::Run => {
                let list = &self.field.players[tp].main;
                self.core.selection.select_cards = if bottom {
                    list[..count].to_vec()
                } else {
                    list.iter().rev().take(count).copied().collect()
                };
                self.proc.emplace(Unit::SortCard {
                    player: sort_player,
                    is_chain: false,
                });
                Flow::Next
            }
            Stage::Settle => {
                if self.returns_byte(0) as i8 == -1 || count == 0 {
                    return Flow::Done;
                }
                let mut tc = vec![CardId(0); self.core.selection.select_cards.len()];
                for i in 0..count {
                    tc[usize::from(self.returns_byte(i))] = self.core.selection.select_cards[i];
                }
                for i in 0..count {
                    let id = if bottom { tc[i] } else { tc[count - i - 1] };
                    self.emit_move_pair(id, 0, |d| {
                        let seq = d.cards[id.0 as usize].sequence as usize;
                        let list = &mut d.field.players[tp].main;
                        list.remove(seq);
                        if bottom {
                            list.insert(0, id);
                        } else {
                            list.push(id);
                        }
                        d.field.reset_sequence(&mut d.cards, target_player, DECK);
                    });
                }
                if self.core.adjust.deck_reverse_check {
                    if let Some(&ptop) = self.field.players[tp].main.last() {
                        self.emit_deck_top_if_visible(target_player.id(), 0, ptop);
                    }
                }
                Flow::Done
            }
        }
    }

    /// Writes the `MSG_MOVE` around an in-place reorder.
    fn emit_move_pair(&mut self, id: CardId, code: u32, change: impl FnOnce(&mut Self)) {
        let before = self.cards[id.0 as usize].clone();
        self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
        change(self);
        let card = &self.cards[id.0 as usize];
        emit(&mut self.out, |w| {
            w.u8(c::MSG_MOVE as u8).u32(code);
            before.write_info_location(w);
            card.write_info_location(w);
            w.u32(card.reason);
        });
    }

    /// Upstream: the monster branch of `SpellSet` step 2 / `SpellSetGroup` step 4: a monster Set in the Spell/Trap Zone
    /// takes the type `EFFECT_MONSTER_SSET` gives it (`EFFECT_CHANGE_TYPE`, reset with the card's events).
    fn add_monster_sset_type(&mut self, target: CardId) {
        if u64::from(self.cards[target.0 as usize].data.card_type) & c::TYPE_MONSTER == 0 {
            return;
        }
        let pe = self
            .card_is_affected_by_effect(target, c::EFFECT_MONSTER_SSET as u32)
            .expect("a monster in the Spell/Trap Zone has EFFECT_MONSTER_SSET");
        let value = self.effect_get_value(pe, None, &[]);
        let mut fx =
            crate::script::effect::EffectData::new(Some(target), crate::chain::PLAYER_NONE);
        fx.kind = c::EFFECT_TYPE_SINGLE as u16;
        fx.code = c::EFFECT_CHANGE_TYPE as u32;
        fx.reset_flag = (c::RESET_EVENT + 0x1fe_0000) as u32;
        fx.value = value as i32;
        self.effects.push(fx);
        self.register_pushed_effect();
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(target, id)
            .expect("the monster set type effect is always registrable");
    }

    /// Upstream: `field::process(Processors::SpellSet&)`.
    pub(super) fn spell_set(
        &mut self,
        setplayer: Player,
        toplayer: Player,
        target: CardId,
        state: SpellSetStep,
    ) -> Flow {
        let card = &self.cards[target.0 as usize];
        let is_field = u64::from(card.data.card_type) & c::TYPE_FIELD != 0;
        match state {
            SpellSetStep::Check => {
                if !is_field && self.useable_count(toplayer, SZONE, 0xff).count <= 0 {
                    return Flow::Done;
                }
                if u64::from(card.data.card_type) & c::TYPE_MONSTER != 0
                    && self
                        .card_is_affected_by_effect(target, c::EFFECT_MONSTER_SSET as u32)
                        .is_none()
                    || self.cards[target.0 as usize].location == SZONE
                {
                    return Flow::Done;
                }
                if self.sset_blocked(target, setplayer.id()) {
                    return Flow::Done;
                }
                for e in self.card_filter_effect(target, c::EFFECT_SSET_COST as u32, false) {
                    if self.effects[e.0 as usize].operation != 0 {
                        self.events
                            .sub_solving_event
                            .push(crate::chain::TEvent::default());
                        self.proc.emplace(Unit::ExecuteOperation {
                            effect: e,
                            player: setplayer.id(),
                        });
                    }
                }
                Flow::Next
            }
            SpellSetStep::Move => {
                let zone = if is_field { 1 << 5 } else { 0xff };
                self.card_enable_field_effect(target, false);
                self.move_to_field(
                    target,
                    setplayer,
                    toplayer,
                    SZONE,
                    c::POS_FACEDOWN as u32,
                    false,
                    zone,
                );
                Flow::Next
            }
            SpellSetStep::Finish => {
                self.core.phase_action = true;
                self.cards[target.0 as usize].status |= c::STATUS_SET_TURN as u32;
                self.add_monster_sset_type(target);
                let card = &self.cards[target.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_SET as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                self.adjust_instant();
                self.raise_event(
                    Some(target),
                    c::EVENT_SSET as u32,
                    None,
                    0,
                    setplayer.id(),
                    setplayer.id(),
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[usize::from(setplayer.id())] |= timing::SSET;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SpellSetGroup&)` for Spell and Trap cards with no
    /// Set-restricting or Set-cost effect in play (those assert).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spell_set_group(
        &mut self,
        setplayer: Player,
        toplayer: Player,
        targets: &[CardId],
        confirm: bool,
        reason_effect: Option<crate::ids::EffectId>,
        set_cards: &mut Vec<CardId>,
        pre_set: &mut Vec<CardId>,
        done: &mut Vec<CardId>,
        used_zones: &mut u32,
        seqs: &mut Vec<u8>,
        state: SpellSetGroupStep,
    ) -> Flow {
        match state {
            SpellSetGroupStep::Collect => {
                self.core.selection.operated_set.clear();
                for &t in targets {
                    let (ty, location) = (
                        u64::from(self.cards[t.0 as usize].data.card_type),
                        self.cards[t.0 as usize].location,
                    );
                    let no_room = ty & c::TYPE_FIELD == 0
                        && self
                            .useable_count_other(
                                Some(t),
                                toplayer.id(),
                                SZONE,
                                setplayer.id(),
                                crate::zones::LOCATION_REASON_TOFIELD,
                                0xff,
                            )
                            .0
                            <= 0;
                    if no_room
                        || (ty & c::TYPE_MONSTER != 0
                            && self
                                .card_is_affected_by_effect(t, c::EFFECT_MONSTER_SSET as u32)
                                .is_none())
                        || location == SZONE
                        || self.sset_blocked(t, setplayer.id())
                    {
                        continue;
                    }
                    set_cards.push(t);
                }
                set_cards.sort_unstable();
                set_cards.dedup();
                if set_cards.is_empty() {
                    self.set_returns_i32(0);
                    return Flow::Done;
                }
                for &t in set_cards.iter() {
                    for e in self.card_filter_effect(t, c::EFFECT_SSET_COST as u32, false) {
                        if self.effects[e.0 as usize].operation != 0 {
                            self.events
                                .sub_solving_event
                                .push(crate::chain::TEvent::default());
                            self.proc.emplace(Unit::ExecuteOperation {
                                effect: e,
                                player: setplayer.id(),
                            });
                        }
                    }
                }
                pre_set.clear();
                done.clear();
                *used_zones = 0;
                seqs.clear();
                self.core.phase_action = true;
                Flow::Next
            }
            SpellSetGroupStep::Pick => {
                let target = set_cards[0];
                if u64::from(self.cards[target.0 as usize].data.card_type) & c::TYPE_FIELD != 0 {
                    self.set_returns_byte(2, 5);
                    return Flow::Next;
                }
                let (_, mut flag) = self.useable_count_other(
                    Some(target),
                    toplayer.id(),
                    SZONE,
                    setplayer.id(),
                    crate::zones::LOCATION_REASON_TOFIELD,
                    0xff,
                );
                flag |= *used_zones;
                let flag = if setplayer == toplayer {
                    ((flag & 0xff) << 8) | 0xffff_00ff
                } else {
                    ((flag & 0xff) << 24) | 0xff_ffff
                } | 0xe080_e080;
                let code = self.cards[target.0 as usize].data.code;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(setplayer.id())
                        .u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace {
                    player: setplayer,
                    flag,
                    count: 1,
                    disable_field: false,
                });
                Flow::Next
            }
            SpellSetGroupStep::Record => {
                let target = set_cards.remove(0);
                let seq = self.returns_byte(2);
                seqs.push(seq);
                pre_set.push(target);
                *used_zones |= 1 << seq;
                if !set_cards.is_empty() {
                    return Flow::goto(SpellSetGroupStep::Pick);
                }
                Flow::Next
            }
            SpellSetGroupStep::Place => {
                let target = pre_set[0];
                self.card_enable_field_effect(target, false);
                let zone =
                    if u64::from(self.cards[target.0 as usize].data.card_type) & c::TYPE_FIELD != 0
                    {
                        1 << 5
                    } else {
                        let mut zone = 0;
                        for i in 0..7 {
                            zone = 1 << i;
                            if *used_zones & zone != 0 {
                                *used_zones &= !zone;
                                break;
                            }
                        }
                        zone
                    };
                self.move_to_field_confirm(
                    target,
                    setplayer,
                    toplayer,
                    SZONE,
                    c::POS_FACEDOWN as u32,
                    false,
                    zone,
                    false,
                );
                Flow::Next
            }
            SpellSetGroupStep::Commit => {
                let target = pre_set.remove(0);
                self.cards[target.0 as usize].status |= c::STATUS_SET_TURN as u32;
                self.add_monster_sset_type(target);
                let card = &self.cards[target.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_SET as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                done.push(target);
                if !pre_set.is_empty() {
                    return Flow::goto(SpellSetGroupStep::Place);
                }
                Flow::Next
            }
            SpellSetGroupStep::Confirm => {
                if confirm {
                    let infos: Vec<(u32, u8, u8, u32)> = done
                        .iter()
                        .map(|&id| {
                            let k = &self.cards[id.0 as usize];
                            (
                                k.data.code,
                                k.controller.map_or(2, Player::id),
                                k.location,
                                k.sequence,
                            )
                        })
                        .collect();
                    emit!(self, |w| {
                        w.u8(c::MSG_CONFIRM_CARDS as u8)
                            .u8(toplayer.id())
                            .u32(infos.len() as u32);
                        for (code, controller, location, sequence) in infos {
                            w.u32(code).u8(controller).u8(location).u32(sequence);
                        }
                    });
                }
                Flow::Next
            }
            SpellSetGroupStep::Count => {
                self.core.selection.operated_set = done.clone();
                let mut ct = done.len();
                if *used_zones & (1 << 5) != 0 {
                    ct -= 1;
                }
                if ct <= 1 {
                    return Flow::Next;
                }
                let ids = done.clone();
                // the message carries each card's location before the shuffle moves it
                let mut infos: Vec<crate::card::Card> = Vec::new();
                for (i, &id) in ids.iter().enumerate() {
                    if u64::from(self.cards[id.0 as usize].data.card_type) & c::TYPE_FIELD != 0 {
                        continue;
                    }
                    let seq = seqs[i];
                    infos.push(self.cards[id.0 as usize].clone());
                    self.field.players[usize::from(toplayer.id())].szone[usize::from(seq)] =
                        Some(id);
                    self.cards[id.0 as usize].sequence = u32::from(seq);
                }
                emit!(self, |w| {
                    w.u8(c::MSG_SHUFFLE_SET_CARD as u8)
                        .u8(c::LOCATION_SZONE as u8)
                        .u8(ct as u8);
                    for k in &infos {
                        k.write_info_location(w);
                    }
                    for _ in 0..ct {
                        w.u8(0).u8(0).u32(0).u32(0);
                    }
                });
                Flow::Next
            }
            SpellSetGroupStep::Raise => {
                self.adjust_instant();
                let cards = self.core.selection.operated_set.clone();
                self.raise_event_cards(
                    Some(cards),
                    c::EVENT_SSET as u32,
                    reason_effect,
                    0,
                    setplayer.id(),
                    setplayer.id(),
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[usize::from(setplayer.id())] |= timing::SSET;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Next
            }
            SpellSetGroupStep::Finish => {
                self.set_returns_i32(self.core.selection.operated_set.len() as i32);
                Flow::Done
            }
        }
    }

    /// The Pendulum Zones `move_to_field`'s place step offers (`pzone`): the encoded `MSG_SELECT_PLACE` flag (set bits
    /// cannot be chosen), `None` when neither zone is usable. Shared by the move step and the hand place query.
    pub(crate) fn pzone_place_flag(
        &self,
        player: Player,
        move_player: Player,
        zone: u32,
    ) -> Option<u32> {
        let mut flag = 0u32;
        for side in 0..2u32 {
            let slot = self.field.pzone_index(side);
            if self.field.pzone_useable(player, side) && zone & (1 << side) != 0 {
                flag |= 1 << (slot + 8);
            }
        }
        if flag == 0 {
            return None;
        }
        if move_player != player {
            flag <<= 16;
        }
        Some(!flag)
    }

    /// The zone count and the raw taken-zone flag (bits 0..7 of `location`) of `move_to_field`'s place step: upstream
    /// `get_useable_count` with the step's location reason, the Extra Monster Zones a non-rule `zone` names, and the
    /// zones outside `zone` for the Spell & Trap Zone. Shared by the move step and the hand place query.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_zone_count(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        zone: u32,
        location_reason: u32,
        rule: bool,
    ) -> (i32, u32) {
        use crate::zones::{LOCATION_REASON_SET, LOCATION_REASON_SPSUMMON, LOCATION_REASON_SUMMON};
        let real_reason = if location_reason != 0 {
            if location_reason != LOCATION_REASON_SUMMON
                && location_reason != LOCATION_REASON_SPSUMMON
                && location_reason != LOCATION_REASON_SET
            {
                location_reason
            } else {
                crate::zones::LOCATION_REASON_TOFIELD
            }
        } else if self.cards[target.0 as usize].location == MZONE {
            crate::zones::LOCATION_REASON_CONTROL
        } else {
            crate::zones::LOCATION_REASON_TOFIELD
        };
        let (mut count, mut flag) = self.useable_count_card(
            Some(target),
            player.id(),
            location,
            move_player.id(),
            real_reason,
            zone,
        );
        if location == MZONE && zone & 0x60 != 0 && zone != 0xff && !rule {
            let pl = player;
            if zone & 0x20 != 0 && self.field.is_location_useable(pl, MZONE, 5) {
                flag &= !(1 << 5);
                count += 1;
            }
            if zone & 0x40 != 0 && self.field.is_location_useable(pl, MZONE, 6) {
                flag &= !(1 << 6);
                count += 1;
            }
        }
        if location == SZONE {
            flag |= !zone;
        }
        (count, flag)
    }

    /// Upstream: `field::process(Processors::MoveToField&)`, effect-free, a fresh card (`ret == 0`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn move_to_field_unit(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        positions: u32,
        enable: bool,
        zone: u32,
        confirm: bool,
        ret: u8,
        location_reason: u32,
        pzone: bool,
        rule: bool,
        state: MoveToFieldStep,
    ) -> Flow {
        let card = &self.cards[target.0 as usize];
        let is_field_spell = u64::from(card.data.card_type) & c::TYPE_FIELD != 0
            && u64::from(card.data.card_type) & (c::TYPE_SPELL | c::TYPE_TRAP) != 0;
        match state {
            MoveToFieldStep::Begin => {
                self.set_returns_i32(0);
                if ret == 1 {
                    let k = &self.cards[target.0 as usize];
                    let same_owner = k.reason & c::REASON_TEMPORARY as u32 != 0
                        && k.reason_effect
                            .and_then(|e| self.effects[e.0 as usize].owner)
                            == self
                                .core
                                .reason_effect
                                .and_then(|e| self.effects[e.0 as usize].owner);
                    if !same_owner {
                        return Flow::Done;
                    }
                }
                if location == SZONE && zone == 1 << 5 && is_field_spell {
                    if let Some(old) = self.field.players[usize::from(player.id())].szone[5] {
                        let controller =
                            self.cards[old.0 as usize].controller.expect("on the field");
                        if self.field.is_flag(c::DUEL_1_FACEUP_FIELD) {
                            self.destroy_cards(
                                vec![old],
                                None,
                                c::REASON_RULE as u32,
                                controller.id(),
                                0,
                            );
                        } else {
                            self.send_to_grave(
                                vec![old],
                                c::REASON_RULE as u32,
                                Some(controller),
                                None,
                            );
                        }
                        self.adjust_all();
                    }
                    // the zone is fixed (step 1 uses sequence 5): no count, no prompt
                    return Flow::Next;
                }
                if pzone
                    && location == SZONE
                    && self.cards[target.0 as usize].is_pendulum()
                    && self.field.is_flag(c::DUEL_PZONE)
                {
                    let Some(flag) = self.pzone_place_flag(player, move_player, zone) else {
                        return Flow::Done;
                    };
                    let code = self.cards[target.0 as usize].data.code;
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(move_player.id())
                            .u64(u64::from(code));
                    });
                    self.proc.emplace(Unit::SelectPlace {
                        player: move_player,
                        flag,
                        count: 1,
                        disable_field: false,
                    });
                    return Flow::Next;
                }
                let (count, flag) = self.place_zone_count(
                    target,
                    move_player,
                    player,
                    location,
                    zone,
                    location_reason,
                    rule,
                );
                if ret == 1
                    && (count <= 0
                        || self.cards[target.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0
                        || (positions & c::POS_FACEDOWN as u32 == 0
                            && self.check_unique_onfield(
                                target,
                                player.id(),
                                u32::from(location),
                                None,
                            )))
                {
                    // cannot return: the card goes to the Graveyard and the move reports failure
                    let (re, rp) = (
                        self.core.reason_effect,
                        Player::from_id(self.core.reason_player),
                    );
                    self.send_to_grave_by(vec![target], re, c::REASON_RULE as u32, rp, None);
                    return Flow::goto(MoveToFieldStep::Fail);
                }
                if count <= 0 || !flag == 0 {
                    return Flow::Done;
                }
                // a single allowed zone needs no prompt
                if !confirm && zone & zone.wrapping_sub(1) == 0 {
                    let seq = zone.trailing_zeros() as u8;
                    self.set_returns_byte(2, seq);
                    return Flow::Next;
                }
                // a Trap Monster turned face-down goes back to the Spell/Trap Zone of the sequence it occupied
                if ret == 2 && !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE) {
                    let seq = self.cards[target.0 as usize].previous.sequence as u8;
                    self.set_returns_byte(2, seq);
                    return Flow::Next;
                }
                // `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE`: the opponent picks the zone (each applicable effect hands the choice over again)
                let mut move_player = move_player;
                if location_reason == crate::zones::LOCATION_REASON_SUMMON
                    || location_reason == crate::zones::LOCATION_REASON_SPSUMMON
                    || location_reason == crate::zones::LOCATION_REASON_SET
                {
                    for peff in self.filter_player_effect(
                        move_player.id(),
                        c::EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE,
                    ) {
                        let d = &self.effects[peff.0 as usize];
                        if d.flag[0] & crate::chain::eflag::COUNT_LIMIT != 0 && d.count_limit == 0 {
                            continue;
                        }
                        let op = d.operation;
                        if op != 0 {
                            let args = [
                                crate::effects::CArg::Effect(Some(peff)),
                                crate::effects::CArg::Card(target),
                                crate::effects::CArg::Int(i64::from(move_player.id())),
                                crate::effects::CArg::Int(i64::from(location_reason)),
                            ];
                            if !self.check_condition_args(op, &args) {
                                continue;
                            }
                        }
                        self.effect_dec_count(peff, 2);
                        move_player = Player::from_id(1 - move_player.id()).expect("a player id");
                    }
                }
                let flag = encode_place_flag(flag, location, move_player == player);
                let code = self.cards[target.0 as usize].data.code;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(move_player.id())
                        .u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace {
                    player: move_player,
                    flag,
                    count: 1,
                    disable_field: false,
                });
                Flow::Next
            }
            MoveToFieldStep::Choose => {
                let mut seq = u32::from(self.returns_byte(2));
                if location == SZONE && zone == 1 << 5 && is_field_spell {
                    seq = 5;
                }
                if ret != 1 && location != self.cards[target.0 as usize].location {
                    let cur = self.cards[target.0 as usize].location;
                    let mut resetflag = 0u64;
                    if u64::from(location) & c::LOCATION_ONFIELD != 0 {
                        resetflag |= c::RESET_TOFIELD;
                    }
                    if u64::from(cur) & c::LOCATION_ONFIELD != 0 {
                        resetflag |= c::RESET_LEAVE;
                    }
                    let pre_trap = self
                        .card_is_affected_by_effect(target, c::EFFECT_PRE_MONSTER as u32)
                        .is_some_and(|e| {
                            self.effects[e.0 as usize].value as u32 as u64 & c::TYPE_TRAP != 0
                        });
                    if u64::from(location) & c::LOCATION_ONFIELD != 0
                        && u64::from(cur) & c::LOCATION_ONFIELD != 0
                        && !pre_trap
                        && ret != 2
                    {
                        resetflag |= c::RESET_MSCHANGE;
                    }
                    self.card_reset(target, resetflag as u32, c::RESET_EVENT as u32);
                    self.card_clear_card_target(target);
                }
                if u64::from(self.cards[target.0 as usize].location) & c::LOCATION_ONFIELD == 0 {
                    self.cards[target.0 as usize].relate_effect.clear();
                }
                let card = &mut self.cards[target.0 as usize];
                if ret == 1 {
                    card.reason &= !(c::REASON_TEMPORARY as u32);
                }
                if (ret == 0 && location != card.location) || ret == 1 {
                    card.status &= !((c::STATUS_SUMMON_TURN
                        | c::STATUS_FLIP_SUMMON_TURN
                        | c::STATUS_SPSUMMON_TURN
                        | c::STATUS_SET_TURN
                        | c::STATUS_FORM_CHANGED) as u32);
                }
                card.temp_sequence = seq;
                if location != MZONE {
                    self.set_returns_i32(positions as i32);
                    return Flow::Next;
                }
                if u64::from(card.data.card_type) & c::TYPE_LINK != 0
                    && u64::from(card.data.card_type) & c::TYPE_MONSTER != 0
                {
                    self.set_returns_i32(c::POS_FACEUP_ATTACK as i32);
                    return Flow::Next;
                }
                let code = card.data.code;
                self.proc.emplace(Unit::SelectPosition {
                    player: move_player,
                    code,
                    positions,
                });
                Flow::Next
            }
            MoveToFieldStep::Place => {
                if self.core.adjust.deck_reverse_check
                    && self.cards[target.0 as usize].location == DECK
                {
                    let k = &self.cards[target.0 as usize];
                    let (curp, curs) = (k.controller.map_or(0, Player::id), k.sequence as usize);
                    let main = &self.field.players[usize::from(curp)].main;
                    if curs > 0 && curs == main.len() - 1 {
                        let ptop = main[curs - 1];
                        self.emit_deck_top_if_visible(curp, 1, ptop);
                    }
                }
                let before = self.cards[target.0 as usize].clone();
                self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                let seq = before.temp_sequence;
                // Upstream ignores the result of `field::move_card`. It really can fail: a Trap Monster turned
                // face-down (`ret == 2`, without DUEL_TRAP_MONSTERS_NOT_USE_ZONE) is sent back to the Spell/Trap
                // Zone of its previous sequence without a prompt, and that slot may meanwhile be used or disabled
                // (e.g. by an EFFECT_USE_EXTRA_SZONE choice). The card then stays where it is and the rest of
                // the step (MSG_MOVE with unchanged locations, position) runs unchanged, exactly as upstream.
                let _moved = self.move_card(player, target, location, seq, pzone);
                let position = self.returns_i32() as u32;
                let card = &mut self.cards[target.0 as usize];
                card.position = position;
                card.status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                let card = &self.cards[target.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                    before.write_info_location(w);
                    card.write_info_location(w);
                    w.u32(card.reason);
                });
                if self.cards[target.0 as usize].location != MZONE {
                    let equips = self.cards[target.0 as usize].equiping_cards.clone();
                    if !equips.is_empty() {
                        self.destroy_cards(
                            equips.clone(),
                            None,
                            (c::REASON_LOST_TARGET | c::REASON_RULE) as u32,
                            crate::chain::PLAYER_NONE,
                            0,
                        );
                        for e in equips {
                            self.card_unequip(e);
                        }
                    }
                    let mats = self.cards[target.0 as usize].xyz_materials.clone();
                    if !mats.is_empty() {
                        self.send_to_grave(
                            mats,
                            (c::REASON_LOST_TARGET | c::REASON_RULE) as u32,
                            None,
                            None,
                        );
                    }
                }
                if u64::from(self.cards[target.0 as usize].previous.location) == c::LOCATION_SZONE
                    && self.cards[target.0 as usize].equiping_target.is_some()
                {
                    self.card_unequip(target);
                }
                if self.cards[target.0 as usize].location == MZONE {
                    self.must_use_mzone_spend(target, move_player.id(), location_reason);
                    if let Some(pre) =
                        self.card_is_affected_by_effect(target, c::EFFECT_PRE_MONSTER as u32)
                    {
                        self.pre_monster_to_monster(target, pre);
                    }
                }
                if enable
                    || (ret == 1
                        && self.cards[target.0 as usize].position as u64 & c::POS_FACEUP != 0)
                {
                    self.card_enable_field_effect(target, true);
                }
                if ret == 1
                    && self.cards[target.0 as usize].location == MZONE
                    && self.cards[target.0 as usize].data.card_type as u64 & c::TYPE_MONSTER == 0
                {
                    self.send_to_grave(vec![target], c::REASON_RULE as u32, None, None);
                    self.adjust_disable_check_list();
                    return Flow::Next;
                }
                let k = &self.cards[target.0 as usize];
                let (reason_effect, reason, reason_player, from_grave) = (
                    k.reason_effect,
                    k.reason,
                    k.reason_player,
                    u64::from(k.previous.location) == c::LOCATION_GRAVE,
                );
                if from_grave {
                    self.raise_single_event(
                        target,
                        None,
                        c::EVENT_LEAVE_GRAVE as u32,
                        reason_effect,
                        reason,
                        move_player.id(),
                        0,
                        0,
                    );
                    self.raise_event(
                        Some(target),
                        c::EVENT_LEAVE_GRAVE as u32,
                        reason_effect,
                        reason,
                        move_player.id(),
                        0,
                        0,
                    );
                }
                self.raise_single_event(
                    target,
                    None,
                    c::EVENT_MOVE as u32,
                    reason_effect,
                    reason,
                    reason_player,
                    0,
                    0,
                );
                self.raise_event(
                    Some(target),
                    c::EVENT_MOVE as u32,
                    reason_effect,
                    reason,
                    reason_player,
                    0,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                self.adjust_disable_check_list();
                Flow::Next
            }
            MoveToFieldStep::Fail => {
                self.set_returns_i32(0);
                Flow::Done
            }
            MoveToFieldStep::Succeed => {
                self.set_returns_i32(1);
                Flow::Done
            }
        }
    }

    /// Upstream: `MoveToField` step 2, a card with `EFFECT_PRE_MONSTER` that reached the Monster Zone: it becomes a monster for good
    /// (`EFFECT_CHANGE_TYPE`), and a Trap Monster also takes the Spell/Trap Zone of the same sequence (`EFFECT_USE_EXTRA_SZONE`).
    fn pre_monster_to_monster(&mut self, target: CardId, pre: crate::ids::EffectId) {
        let mut kind = self.effects[pre.0 as usize].value as u32 as u64;
        if kind & c::TYPE_TRAP != 0 {
            kind |= c::TYPE_TRAPMONSTER | u64::from(self.cards[target.0 as usize].data.card_type);
        }
        self.card_reset(target, c::EFFECT_PRE_MONSTER as u32, c::RESET_CODE as u32);
        let mut fx =
            crate::script::effect::EffectData::new(Some(target), crate::chain::PLAYER_NONE);
        fx.kind = c::EFFECT_TYPE_SINGLE as u16;
        fx.code = c::EFFECT_CHANGE_TYPE as u32;
        fx.flag[0] = 0x400; // EFFECT_FLAG_CANNOT_DISABLE
        fx.reset_flag = (c::RESET_EVENT + 0x1fc_0000) as u32;
        fx.value = (c::TYPE_MONSTER | kind) as i32;
        self.effects.push(fx);
        self.register_pushed_effect();
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(target, id)
            .expect("the type effect is always registrable");
        if !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE)
            && kind & c::TYPE_TRAPMONSTER != 0
        {
            let seq = self.cards[target.0 as usize].previous.sequence;
            let mut fx =
                crate::script::effect::EffectData::new(Some(target), crate::chain::PLAYER_NONE);
            fx.kind = c::EFFECT_TYPE_FIELD as u16;
            fx.range = c::LOCATION_MZONE as u16;
            fx.code = c::EFFECT_USE_EXTRA_SZONE as u32;
            fx.flag[0] = 0x400;
            fx.reset_flag = (c::RESET_EVENT + 0x1fe_0000) as u32;
            fx.value = 1 + (0x1_0000i32 << seq);
            self.effects.push(fx);
            self.register_pushed_effect();
            let id = crate::ids::EffectId(
                u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
            );
            self.card_add_effect(target, id)
                .expect("the zone effect is always registrable");
        }
    }

    /// Upstream: `field::process(Processors::SelectPlace&)`.
    pub(super) fn select_place(
        &mut self,
        player: Player,
        flag: u32,
        count: u8,
        disable_field: bool,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if count == 0 {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                self.simple_ai_place(flag);
                return Flow::Done;
            }
            let msg = if disable_field {
                c::MSG_SELECT_DISFIELD
            } else {
                c::MSG_SELECT_PLACE
            };
            emit!(self, |w| {
                w.u8(msg as u8).u8(player.id()).u8(count).u32(flag);
            });
            self.set_returns_byte(0, 0);
            return Flow::Next;
        }
        let mut taken = flag;
        let mut at = 0usize;
        for _ in 0..count {
            let who = self.returns_byte(at);
            let location = self.returns_byte(at + 1);
            let sequence = self.returns_byte(at + 2);
            let ok = who <= 1
                && (location == MZONE || location == SZONE)
                && sequence <= 7 - u8::from(location == MZONE)
                && {
                    let mut bit = 1u32 << sequence;
                    if location == SZONE {
                        bit <<= 8;
                    }
                    if who != player.id() {
                        bit <<= 16;
                    }
                    let free = bit & taken == 0;
                    taken |= bit;
                    free
                };
            if !ok {
                emit!(self, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            at += 3;
        }
        Flow::Done
    }

    /// Upstream: the `DUEL_SIMPLE_AI` branch of `SelectPlace`: the AI takes the first free zone in a fixed preference order.
    fn simple_ai_place(&mut self, flag: u32) {
        let flag = !flag;
        let (who, location, filter, pzone);
        if flag & 0x7f != 0 {
            (who, location, filter, pzone) = (1u8, MZONE, flag & 0x7f, false);
        } else if flag & 0x1f00 != 0 {
            (who, location, filter, pzone) = (1, SZONE, (flag >> 8) & 0x1f, false);
        } else if flag & 0xc000 != 0 {
            (who, location, filter, pzone) = (1, SZONE, (flag >> 14) & 0x3, true);
        } else if flag & 0x7f_0000 != 0 {
            (who, location, filter, pzone) = (0, MZONE, (flag >> 16) & 0x7f, false);
        } else if flag & 0x1f00_0000 != 0 {
            (who, location, filter, pzone) = (0, SZONE, (flag >> 24) & 0x1f, false);
        } else {
            (who, location, filter, pzone) = (0, SZONE, (flag >> 30) & 0x3, true);
        }
        self.set_returns_byte(0, who);
        self.set_returns_byte(1, location);
        if !pzone {
            for (bit, seq) in [
                (0x40u32, 6u8),
                (0x20, 5),
                (0x4, 2),
                (0x2, 1),
                (0x8, 3),
                (0x1, 0),
                (0x10, 4),
            ] {
                if filter & bit != 0 {
                    self.set_returns_byte(2, seq);
                    break;
                }
            }
        } else if filter & 0x1 != 0 {
            self.set_returns_byte(2, 6);
        } else if filter & 0x2 != 0 {
            self.set_returns_byte(2, 7);
        }
    }

    /// Upstream: `field::process(Processors::SelectPosition&)`.
    pub(super) fn select_position(
        &mut self,
        player: Player,
        code: u32,
        positions: u32,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            if positions == 0 {
                self.set_returns_i32(c::POS_FACEUP_ATTACK as i32);
                return Flow::Done;
            }
            let positions = positions & 0xf;
            if matches!(positions, 1 | 2 | 4 | 8) {
                self.set_returns_i32(positions as i32);
                return Flow::Done;
            }
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                let pick = if positions & 0x4 != 0 {
                    0x4
                } else if positions & 0x1 != 0 {
                    0x1
                } else if positions & 0x8 != 0 {
                    0x8
                } else {
                    0x2
                };
                self.set_returns_i32(pick);
                return Flow::Done;
            }
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_POSITION as u8)
                    .u8(player.id())
                    .u32(code)
                    .u8(positions as u8);
            });
            self.set_returns_i32(0);
            return Flow::Next;
        }
        let pos = self.returns_i32() as u32;
        if !matches!(pos, 1 | 2 | 4 | 8) || pos & positions == 0 {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        Flow::Done
    }
}

#[allow(dead_code)]
const _: u8 = HAND; // HAND is used by callers in the parent module

/// Upstream: `is_declarable` (playerop.cpp): runs the opcode stack over a card's data.
pub(crate) fn is_declarable(cd: &crate::api::CardData, opcodes: &[u64]) -> bool {
    const MARINE_DOLPHIN: u32 = 78_734_254;
    const TWINKLE_MOSS: u32 = 13_857_930;
    let mut stack: Vec<i64> = Vec::new();
    let (mut alias, mut token) = (false, false);
    let bin = |stack: &mut Vec<i64>, f: &dyn Fn(i64, i64) -> i64| {
        if stack.len() >= 2 {
            let rhs = stack.pop().expect("len checked");
            let lhs = stack.pop().expect("len checked");
            stack.push(f(lhs, rhs));
        }
    };
    let un = |stack: &mut Vec<i64>, f: &dyn Fn(i64) -> i64| {
        if let Some(v) = stack.pop() {
            stack.push(f(v));
        }
    };
    for &op in opcodes {
        match op {
            c::OPCODE_ADD => bin(&mut stack, &|a, b| a.wrapping_add(b)),
            c::OPCODE_SUB => bin(&mut stack, &|a, b| a.wrapping_sub(b)),
            c::OPCODE_MUL => bin(&mut stack, &|a, b| a.wrapping_mul(b)),
            c::OPCODE_DIV => bin(&mut stack, &|a, b| a.checked_div(b).unwrap_or(0)),
            c::OPCODE_AND => bin(&mut stack, &|a, b| i64::from(a != 0 && b != 0)),
            c::OPCODE_OR => bin(&mut stack, &|a, b| i64::from(a != 0 || b != 0)),
            c::OPCODE_NEG => un(&mut stack, &|v| v.wrapping_neg()),
            c::OPCODE_NOT => un(&mut stack, &|v| i64::from(v == 0)),
            c::OPCODE_BAND => bin(&mut stack, &|a, b| a & b),
            c::OPCODE_BOR => bin(&mut stack, &|a, b| a | b),
            c::OPCODE_BXOR => bin(&mut stack, &|a, b| a ^ b),
            c::OPCODE_BNOT => un(&mut stack, &|v| !v),
            c::OPCODE_LSHIFT => bin(&mut stack, &|a, b| a.checked_shl(b as u32).unwrap_or(0)),
            c::OPCODE_RSHIFT => bin(&mut stack, &|a, b| a.checked_shr(b as u32).unwrap_or(0)),
            c::OPCODE_ISCODE => un(&mut stack, &|v| i64::from(cd.code == v as u32)),
            c::OPCODE_ISTYPE => un(&mut stack, &|v| i64::from(cd.card_type) & v),
            c::OPCODE_ISRACE => un(&mut stack, &|v| (cd.race as i64) & v),
            c::OPCODE_ISATTRIBUTE => un(&mut stack, &|v| i64::from(cd.attribute) & v),
            c::OPCODE_GETCODE => stack.push(i64::from(cd.code)),
            c::OPCODE_GETTYPE => stack.push(i64::from(cd.card_type)),
            c::OPCODE_GETRACE => stack.push(cd.race as i64),
            c::OPCODE_GETATTRIBUTE => stack.push(i64::from(cd.attribute)),
            c::OPCODE_ISSETCARD => {
                if let Some(v) = stack.pop() {
                    let set = v as i32;
                    let (settype, subtype) = ((set & 0xfff) as u16, (set & 0xf000) as u16);
                    let hit = cd
                        .setcodes
                        .iter()
                        .any(|sc| sc & 0xfff == settype && sc & 0xf000 & subtype == subtype);
                    stack.push(i64::from(hit));
                }
            }
            c::OPCODE_ALLOW_ALIASES => alias = true,
            c::OPCODE_ALLOW_TOKENS => token = true,
            other => stack.push(other as i64),
        }
    }
    if stack.len() != 1 || stack[0] == 0 {
        return false;
    }
    let both = (c::TYPE_MONSTER | c::TYPE_TOKEN) as u32;
    cd.code == MARINE_DOLPHIN
        || cd.code == TWINKLE_MOSS
        || ((alias || cd.alias == 0) && (token || cd.card_type & both != both))
}

/// `move_to_field`'s `MSG_SELECT_PLACE` flag from the raw taken-zone flag of [`Duel::place_zone_count`]: the zones of
/// `location` on the chooser's side (`same_player`) or the other's, every other zone and the unused bits set.
pub(crate) fn encode_place_flag(flag: u32, location: u8, same_player: bool) -> u32 {
    (if same_player {
        if location == SZONE {
            ((flag & 0xff) << 8) | 0xffff_00ff
        } else {
            (flag & 0xff) | 0xffff_ff00
        }
    } else if location == SZONE {
        ((flag & 0xff) << 24) | 0xff_ffff
    } else {
        ((flag & 0xff) << 16) | 0xff00_ffff
    }) | 0xe080_e080
}

/// `field::move_to_field`'s reading of a symbolic destination (`LOCATION_PZONE`, `FZONE`, `MMZONE`, `STZONE`, `EMZONE`):
/// the zone (Monster or Spell & Trap), its zone mask (the C++ `zone` is a `uint8_t`) and whether it is a Pendulum Zone.
/// `None` for a location that is not a zone. Shared by `Duel.MoveToField`, the activation move and the hand place query.
pub(crate) fn symbolic_destination(dest: u64, zone: u32) -> Option<(u8, u32, bool)> {
    let mut zone = zone & 0xff;
    let mut pzone = false;
    let mut dest = dest;
    if dest == c::LOCATION_PZONE {
        dest = c::LOCATION_SZONE;
        pzone = true;
    }
    if dest == c::LOCATION_FZONE {
        dest = c::LOCATION_SZONE;
        zone = 1 << 5;
    }
    if dest == c::LOCATION_MMZONE {
        dest = c::LOCATION_MZONE;
        zone = 0x1f;
    }
    if dest == c::LOCATION_STZONE {
        dest = c::LOCATION_SZONE;
        zone = 0x1f;
    }
    if dest == c::LOCATION_EMZONE {
        dest = c::LOCATION_MZONE;
        zone = (1 << 5) | (1 << 6);
    }
    let location = (dest & 0xff) as u8;
    (location == MZONE || location == SZONE).then_some((location, zone, pzone))
}

#[cfg(test)]
mod toss_tests {
    use crate::api::{CardData, Duel, DuelError, Host, PlayerConfig};
    use crate::types::constants as c;
    use crate::types::Player;
    use std::borrow::Cow;

    struct NoHost;
    impl Host for NoHost {
        fn card_data(&mut self, _: u32) -> Option<CardData> {
            None
        }
        fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
            None
        }
    }

    /// Runs `body` as the operation of a global effect at the start of a duel, after `setup`. `on(code, condition, operation)`
    /// registers a global continuous effect; every coin and dice event adds its digit to `order` (1 the coin
    /// negate window, 2 the coin event, 3 and 4 the same for dice). Returns the duel and its `MSG_TOSS_*` frames.
    fn toss(setup: &str, body: &str) -> (Duel, Vec<Vec<u8>>) {
        let config = PlayerConfig {
            life_points: 8000,
            starting_draw: 0,
            draw_per_turn: 0,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .player(Player::One, config)
            .player(Player::Two, config)
            .build()
            .unwrap();
        let mut src = format!(
            "order, value = 0, 0
             function on(code, condition, operation)
                 local e = Effect.GlobalEffect(); e:SetType({}); e:SetCode(code)
                 if condition then e:SetCondition(condition) end
                 e:SetOperation(operation)
                 Duel.RegisterEffect(e, 0)
             end\n",
            c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
        );
        for (digit, code) in [
            (1, c::EVENT_TOSS_COIN_NEGATE),
            (2, c::EVENT_TOSS_COIN),
            (3, c::EVENT_TOSS_DICE_NEGATE),
            (4, c::EVENT_TOSS_DICE),
        ] {
            src += &format!(
                "on({code}, nil, function(e, tp, eg, ep, ev) order, value = order * 10 + {digit}, ev end)\n"
            );
        }
        src += &format!(
            "{setup}\non({}, nil, function() {body} end)",
            c::EVENT_STARTUP
        );
        assert!(d.load_script("=t", src.as_bytes()));
        d.start();
        let mut tosses = Vec::new();
        for _ in 0..100 {
            let status = d.process();
            for f in crate::wire::frames(&d.take_messages()).unwrap() {
                if [c::MSG_TOSS_COIN as u8, c::MSG_TOSS_DICE as u8].contains(&f[0]) {
                    tosses.push(f.to_vec());
                }
            }
            if status != crate::Status::Continue {
                break;
            }
        }
        assert_eq!(d.error(), None::<&DuelError>);
        (d, tosses)
    }

    const COIN: u8 = c::MSG_TOSS_COIN as u8;
    const DICE: u8 = c::MSG_TOSS_DICE as u8;

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_chosen_coin_toss_is_reported_like_a_toss() {
        let (mut d, tosses) = toss(
            &format!(
                "on({}, function(e, tp, eg, ep, ev) seen = ep * 10 + ev; return true end,
                    function() Duel.SetCoinResult(1, 0, 1) end)",
                c::EFFECT_TOSS_COIN_CHOOSE
            ),
            "local a, b, c = Duel.TossCoin(1, 3); got = a * 100 + b * 10 + c",
        );
        assert_eq!(tosses, [[COIN, 1, 3, 1, 0, 1]]);
        assert_eq!(d.script_global_integer("got"), Some(101));
        assert_eq!(
            d.script_global_integer("seen"),
            Some(13),
            "player 1, 3 coins"
        );
        assert_eq!(d.script_global_integer("order"), Some(12));
        let value = (1 << 16) | (2 << 8) | 3;
        assert_eq!(
            d.script_global_integer("value"),
            Some(value),
            "tails, heads, count"
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_chosen_dice_roll_is_reported_for_both_players() {
        let (mut d, tosses) = toss(
            &format!(
                "on({}, function(e, tp, eg, ep, ev) seen = ev; return true end,
                    function() Duel.SetDiceResult(6, 5, 1) end)",
                c::EFFECT_TOSS_DICE_CHOOSE
            ),
            "local a, b, c = Duel.TossDice(1, 2, 1); got = a * 100 + b * 10 + c",
        );
        assert_eq!(tosses, [vec![DICE, 1, 2, 6, 5], vec![DICE, 0, 1, 1]]);
        assert_eq!(d.script_global_integer("got"), Some(651));
        assert_eq!(d.script_global_integer("seen"), Some(2 + (1 << 16)));
        assert_eq!(d.script_global_integer("order"), Some(34));
        assert_eq!(d.script_global_integer("value"), Some(2 + (1 << 16)));
    }

    /// A replaced toss reports nothing, raises nothing and leaves the random sequence alone: the next toss is the one a
    /// duel without the effect makes first.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_replaced_toss_is_silent_and_draws_no_random_number() {
        let (_, plain_coins) = toss("", "Duel.TossCoin(0, 5)");
        let (mut d, tosses) = toss(
            &format!(
                "on({}, function() return not done end, function() done = true; Duel.SetCoinResult(0, 1) end)",
                c::EFFECT_TOSS_COIN_REPLACE
            ),
            "local a, b = Duel.TossCoin(0, 2); got, silent = a * 10 + b, order; Duel.TossCoin(0, 5)",
        );
        assert_eq!(d.script_global_integer("got"), Some(1));
        assert_eq!(d.script_global_integer("silent"), Some(0));
        assert_eq!(d.script_global_integer("order"), Some(12));
        assert_eq!(tosses, plain_coins);

        let (_, plain_dice) = toss("", "Duel.TossDice(0, 3, 2)");
        let (mut d, tosses) = toss(
            &format!(
                "on({}, function() return not done end, function() done = true; Duel.SetDiceResult(3, 4) end)",
                c::EFFECT_TOSS_DICE_REPLACE
            ),
            "local a, b = Duel.TossDice(0, 1, 1); got, silent = a * 10 + b, order; Duel.TossDice(0, 3, 2)",
        );
        assert_eq!(d.script_global_integer("got"), Some(34));
        assert_eq!(d.script_global_integer("silent"), Some(0));
        assert_eq!(d.script_global_integer("order"), Some(34));
        assert_eq!(tosses, plain_dice);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn an_effect_whose_condition_fails_leaves_the_toss_random() {
        let body = "Duel.TossCoin(0, 5); Duel.TossDice(0, 3, 2)";
        let (_, plain) = toss("", body);
        assert_eq!(plain.len(), 3);
        let off = [
            c::EFFECT_TOSS_COIN_REPLACE,
            c::EFFECT_TOSS_COIN_CHOOSE,
            c::EFFECT_TOSS_DICE_REPLACE,
            c::EFFECT_TOSS_DICE_CHOOSE,
        ]
        .map(|code| format!("on({code}, function() return false end, function() ran = 1 end)"))
        .join("\n");
        let (mut d, tosses) = toss(&off, body);
        assert_eq!(tosses, plain);
        assert_eq!(d.script_global_integer("order"), Some(1234));
        assert_ne!(d.script_global_integer("ran"), Some(1));
    }

    /// A replacement goes before a choice, and only the first effect that can apply does.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn one_effect_applies_and_a_replacement_goes_first() {
        let (mut d, tosses) = toss(
            &format!(
                "ran = 0
                 on({choose}, nil, function() ran = ran * 10 + 1 end)
                 on({replace}, nil, function() ran = ran * 10 + 2; Duel.SetCoinResult(1) end)
                 on({replace}, nil, function() ran = ran * 10 + 3 end)",
                choose = c::EFFECT_TOSS_COIN_CHOOSE,
                replace = c::EFFECT_TOSS_COIN_REPLACE,
            ),
            "got = Duel.TossCoin(0, 1)",
        );
        assert!(tosses.is_empty());
        assert_eq!(d.script_global_integer("ran"), Some(2));
        assert_eq!(d.script_global_integer("got"), Some(1));
    }

    /// The operation of a choosing effect may toss again, which leaves fewer results than the outer toss reports.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_toss_inside_the_choice_does_not_break_the_report() {
        let on = [
            (c::EFFECT_TOSS_COIN_CHOOSE, "Duel.TossCoin(0, 1)"),
            (c::EFFECT_TOSS_DICE_CHOOSE, "Duel.TossDice(0, 1)"),
        ]
        .map(|(code, again)| {
            format!("on({code}, function() return not busy end, function() busy = true; {again}; busy = false end)")
        })
        .join("\n");
        let (_, tosses) = toss(&on, "Duel.TossCoin(0, 3); Duel.TossDice(0, 2, 1)");
        let shape: Vec<_> = tosses.iter().map(|f| (f[0], f[1], f[2], f.len())).collect();
        assert_eq!(
            shape,
            [
                (COIN, 0, 1, 4),
                (COIN, 0, 3, 6),
                (DICE, 0, 1, 4),
                (DICE, 0, 2, 5),
                (DICE, 1, 1, 4)
            ]
        );
    }
}
