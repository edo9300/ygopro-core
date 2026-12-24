//! Choosing cards and sending them to the Graveyard.
//!
//! Upstream: `Processors::SelectCard`, `Processors::SendTo` (rule moves to the Graveyard only,
//! no effects), `field::send_to`, `field::parse_response_cards`.

use super::{
    emit, timing, DiscardDeckStep, Flow, PromptState, ReleaseStep, SelectTributeStep, SendToStep,
    Unit,
};
use crate::api::Duel;
use crate::card::CardId;
use crate::field::{DECK, GRAVE, HAND, MZONE};
use crate::types::constants as c;
use crate::types::Player;

/// Where `send_to` is taking a card. Upstream: `card::sendto_param`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SendToParam {
    pub(crate) player: Option<Player>,
    pub(crate) position: u32,
    pub(crate) location: u8,
    pub(crate) sequence: u32,
    /// Upstream: bit 4 of `sendto_param.playerid`: the card is affected by `EFFECT_TO_GRAVE_REDIRECT_CB`.
    pub(crate) check_cb: bool,
}

/// Upstream: `field::return_cards`.
#[derive(Debug, Default)]
pub(crate) struct ReturnCards {
    pub(crate) list: Vec<CardId>,
    pub(crate) canceled: bool,
}

impl Duel {
    /// `MSG_DECK_TOP`: the top card of a deck is revealed (`count` cards were taken above it).
    pub(crate) fn emit_deck_top(&mut self, player: u8, count: u32, top: CardId) {
        let (code, position) = (
            self.cards[top.0 as usize].data.code,
            self.cards[top.0 as usize].position,
        );
        emit!(self, |w| {
            w.u8(c::MSG_DECK_TOP as u8)
                .u8(player)
                .u32(count)
                .u32(code)
                .u32(position);
        });
    }

    /// `if(core.adjust.deck_reversed || ptop->current.position == POS_FACEUP_DEFENSE) MSG_DECK_TOP`.
    pub(crate) fn emit_deck_top_if_visible(&mut self, player: u8, count: u32, top: CardId) {
        if self.core.adjust.deck_reversed
            || self.cards[top.0 as usize].position == c::POS_FACEUP_DEFENSE as u32
        {
            self.emit_deck_top(player, count, top);
        }
    }

    /// Upstream: `card::card_operation_sort`, for cards that are not overlay materials.
    pub(super) fn card_operation_less(&self, a: CardId, b: CardId) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let (ca, cb) = (&self.cards[a.0 as usize], &self.cards[b.0 as usize]);
        let ctl = |k: &crate::card::Card| {
            k.overlay_target
                .map_or(k.controller, |t| self.cards[t.0 as usize].controller)
                .map_or(2, Player::id)
        };
        let (pa, pb) = (ctl(ca), ctl(cb));
        if pa != pb {
            let first_is_lower = if pa == 2 || pb == 2 || self.infos.turn_player == Player::One {
                pa < pb
            } else {
                pa > pb
            };
            return if first_is_lower {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if ca.location != cb.location {
            return ca.location.cmp(&cb.location);
        }
        if u64::from(ca.location) & c::LOCATION_OVERLAY != 0 {
            let (ta, tb) = (
                ca.overlay_target
                    .map_or(0, |t| self.cards[t.0 as usize].sequence),
                cb.overlay_target
                    .map_or(0, |t| self.cards[t.0 as usize].sequence),
            );
            return if ta != tb {
                ta.cmp(&tb)
            } else {
                ca.sequence.cmp(&cb.sequence)
            };
        }
        if ca.location
            & (c::LOCATION_DECK | c::LOCATION_EXTRA | c::LOCATION_GRAVE | c::LOCATION_REMOVED) as u8
            != 0
        {
            cb.sequence.cmp(&ca.sequence)
        } else {
            ca.sequence.cmp(&cb.sequence)
        }
    }

    /// Upstream: `parse_response_cards` (the `card*` variant: sorted by address, here by id, and
    /// duplicates are an error).
    fn parse_response_cards(&mut self, cancelable: bool) -> bool {
        self.return_cards = ReturnCards::default();
        let ty = self.returns_i32();
        if (ty.wrapping_add(1) as u32) > 4 {
            return false;
        }
        if ty == -1 {
            if cancelable {
                self.return_cards.canceled = true;
                return true;
            }
            return false;
        }
        let mut list = Vec::new();
        if ty == 3 {
            for i in 0..self.core.selection.select_cards.len() {
                let bit = i + 32;
                if self
                    .returns
                    .get(bit / 8)
                    .is_some_and(|b| b >> (bit % 8) & 1 != 0)
                {
                    list.push(self.core.selection.select_cards[i]);
                }
            }
        } else {
            let size = u32::from_le_bytes([
                self.returns_byte(4),
                self.returns_byte(5),
                self.returns_byte(6),
                self.returns_byte(7),
            ]);
            // More picks than cards must repeat one, an error anyway: refuse before listing up to 2^32 of them.
            if size as usize > self.core.selection.select_cards.len() {
                return false;
            }
            for i in 0..size as usize {
                let idx = match ty {
                    0 => u32::from_le_bytes([0, 1, 2, 3].map(|k| self.returns_byte(8 + i * 4 + k)))
                        as usize,
                    1 => usize::from(u16::from_le_bytes([
                        self.returns_byte(8 + i * 2),
                        self.returns_byte(9 + i * 2),
                    ])),
                    _ => usize::from(self.returns_byte(8 + i)),
                };
                if idx >= self.core.selection.select_cards.len() {
                    return false;
                }
                list.push(self.core.selection.select_cards[idx]);
            }
        }
        list.sort_unstable();
        let before = list.len();
        list.dedup();
        let unique = before == list.len();
        self.return_cards.list = list;
        unique
    }

    /// Upstream: `field::process(Processors::SelectUnselectCard&)`.
    pub(super) fn select_unselect_card(
        &mut self,
        player: Player,
        cancelable: bool,
        min: u16,
        max: u16,
        finishable: bool,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if self.core.selection.select_cards.is_empty()
                && self.core.selection.unselect_cards.is_empty()
            {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                if finishable {
                    self.return_cards.canceled = true;
                } else {
                    let first = if self.core.selection.select_cards.is_empty() {
                        self.core.selection.unselect_cards[0]
                    } else {
                        self.core.selection.select_cards[0]
                    };
                    self.return_cards.list.push(first);
                }
                return Flow::Done;
            }
            let mut cards = std::mem::take(&mut self.core.selection.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let unselect = self.core.selection.unselect_cards.clone();
            let infos = &self.cards;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_UNSELECT_CARD as u8)
                    .u8(player.id())
                    .u8(u8::from(finishable))
                    .u8(u8::from(cancelable))
                    .u32(u32::from(min))
                    .u32(u32::from(max))
                    .u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                }
                w.u32(unselect.len() as u32);
                for id in &unselect {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                }
            });
            self.core.selection.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit!(this, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            Flow::Next
        };
        let ty = self.returns_i32();
        if ty == -1 {
            if cancelable || finishable {
                self.return_cards.canceled = true;
                return Flow::Done;
            }
            return retry(self);
        }
        if ty == 0 || ty > 1 {
            return retry(self);
        }
        let retval = self
            .returns
            .get(4..8)
            .map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])); // `returns.at<int32_t>(1)`: 0 unless all four bytes exist
        let (ns, nu) = (
            self.core.selection.select_cards.len() as i32,
            self.core.selection.unselect_cards.len() as i32,
        );
        if retval < 0 || retval >= ns + nu {
            emit!(self, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        let pick = if retval >= ns {
            self.core.selection.unselect_cards[(retval - ns) as usize]
        } else {
            self.core.selection.select_cards[retval as usize]
        };
        self.return_cards.list.push(pick);
        Flow::Done
    }

    /// Upstream: `field::process(Processors::SelectCardCodes&)`.
    pub(super) fn select_card_codes(
        &mut self,
        player: Player,
        cancelable: bool,
        min: &mut u16,
        max: &mut u16,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.core.selection.return_card_codes = (false, Vec::new());
            self.returns.clear();
            if *max == 0 || self.core.selection.select_cards_codes.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            let n = self.core.selection.select_cards_codes.len();
            *max = (*max).min(u16::try_from(n).unwrap_or(u16::MAX));
            *min = (*min).min(*max);
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                let list: Vec<(u32, u32)> = self
                    .core
                    .selection
                    .select_cards_codes
                    .iter()
                    .take(usize::from(*min))
                    .copied()
                    .collect();
                self.core.selection.return_card_codes = (false, list);
                return Flow::Done;
            }
            let (mn, mx) = (u32::from(*min), u32::from(*max));
            let codes = self.core.selection.select_cards_codes.clone();
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_CARD as u8)
                    .u8(player.id())
                    .u8(u8::from(cancelable || mn == 0))
                    .u32(mn)
                    .u32(mx)
                    .u32(codes.len() as u32);
                for (code, _) in &codes {
                    w.u32(*code).u8(player.id()).u8(0).u32(0).u32(0);
                }
            });
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.core.selection.return_card_codes = (false, Vec::new());
            emit!(this, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            Flow::Next
        };
        let ty = self.returns_i32();
        let n = self.core.selection.select_cards_codes.len();
        if (ty.wrapping_add(1) as u32) > 4 {
            return retry(self);
        }
        let cancelable = cancelable || *min == 0;
        if ty == -1 {
            if cancelable {
                self.core.selection.return_card_codes = (true, Vec::new());
                return Flow::Done;
            }
            return retry(self);
        }
        let mut list = Vec::new();
        if ty == 3 {
            for i in 0..n {
                let bit = i + 32;
                if self
                    .returns
                    .get(bit / 8)
                    .is_some_and(|b| b >> (bit % 8) & 1 != 0)
                {
                    list.push(self.core.selection.select_cards_codes[i]);
                }
            }
        } else {
            let size = u32::from_le_bytes([
                self.returns_byte(4),
                self.returns_byte(5),
                self.returns_byte(6),
                self.returns_byte(7),
            ]);
            // Refused below anyway: refuse before listing up to 2^32 of them.
            if size > u32::from(*max) {
                return retry(self);
            }
            for i in 0..size as usize {
                let idx = match ty {
                    0 => u32::from_le_bytes([0, 1, 2, 3].map(|k| self.returns_byte(8 + i * 4 + k)))
                        as usize,
                    1 => usize::from(u16::from_le_bytes([
                        self.returns_byte(8 + i * 2),
                        self.returns_byte(9 + i * 2),
                    ])),
                    _ => usize::from(self.returns_byte(8 + i)),
                };
                if idx >= n {
                    return retry(self);
                }
                list.push(self.core.selection.select_cards_codes[idx]);
            }
        }
        if list.len() < usize::from(*min) || list.len() > usize::from(*max) {
            return retry(self);
        }
        self.core.selection.return_card_codes = (false, list);
        Flow::Done
    }

    /// Upstream: `field::process(Processors::SelectCard&)`.
    pub(super) fn select_card(
        &mut self,
        player: Player,
        cancelable: bool,
        min: &mut u8,
        max: &mut u8,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if *max == 0 || self.core.selection.select_cards.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            *max =
                (*max).min(u8::try_from(self.core.selection.select_cards.len()).unwrap_or(u8::MAX));
            *min = (*min).min(*max);
            if player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI) {
                let list: Vec<CardId> = self
                    .core
                    .selection
                    .select_cards
                    .iter()
                    .take(usize::from(*min))
                    .copied()
                    .collect();
                self.return_cards.list = list;
                return Flow::Done;
            }
            let mut cards = std::mem::take(&mut self.core.selection.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let (mn, mx) = (u32::from(*min), u32::from(*max));
            let infos = &self.cards;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_CARD as u8)
                    .u8(player.id())
                    .u8(u8::from(cancelable || mn == 0))
                    .u32(mn)
                    .u32(mx)
                    .u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                }
            });
            self.core.selection.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit!(this, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            Flow::Next
        };
        if !self.parse_response_cards(cancelable || *min == 0) {
            return retry(self);
        }
        if self.return_cards.canceled {
            return Flow::Done;
        }
        let n = self.return_cards.list.len();
        if n < usize::from(*min) || n > usize::from(*max) {
            return retry(self);
        }
        Flow::Done
    }

    /// Upstream: `select_sum_check1`.
    pub(crate) fn select_sum_check1(oparam: &[u32], size: usize, index: usize, acc: i32) -> bool {
        if acc == 0 || index == size {
            return false;
        }
        let (o1, o2) = (
            (oparam[index] & 0xffff) as i32,
            (oparam[index] >> 16) as i32,
        );
        if index == size - 1 {
            return acc == o1 || acc == o2;
        }
        (acc > o1 && Self::select_sum_check1(oparam, size, index + 1, acc - o1))
            || (o2 > 0 && acc > o2 && Self::select_sum_check1(oparam, size, index + 1, acc - o2))
    }

    /// Upstream: `field::process(Processors::SelectSum&)`; `must_select_cards` is always empty.
    pub(super) fn select_sum(
        &mut self,
        player: Player,
        acc: u32,
        min: i32,
        max: i32,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if self.core.selection.select_cards.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            let mut cards = std::mem::take(&mut self.core.selection.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let maxv = if max < min { min } else { max };
            let infos = &self.cards;
            let params = &self.core.selection.sum_params;
            let must = &self.core.selection.must_select_cards;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_SUM as u8)
                    .u8(player.id())
                    .u8(u8::from(max == 0))
                    .u32(acc & 0xffff)
                    .u32(min as u32)
                    .u32(maxv as u32)
                    .u32(must.len() as u32);
                for id in must {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                    w.u32(params.get(id).copied().unwrap_or(0));
                }
                w.u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                    w.u32(params.get(id).copied().unwrap_or(0));
                }
            });
            self.core.selection.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit!(this, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            Flow::Next
        };
        if !self.parse_response_cards(false) {
            return retry(self);
        }
        let list = self.return_cards.list.clone();
        let oparam: Vec<u32> = self
            .core
            .selection
            .must_select_cards
            .iter()
            .chain(list.iter())
            .map(|id| self.core.selection.sum_params.get(id).copied().unwrap_or(0))
            .collect();
        if !sum_selection_ok(&oparam, list.len(), acc as i32, min, max) {
            return retry(self);
        }
        Flow::Done
    }

    /// Upstream: `field::send_to(card_set, nullptr, ..., LOCATION_GRAVE, ...)` for rule moves.
    pub(crate) fn send_to_grave(
        &mut self,
        targets: Vec<CardId>,
        reason: u32,
        reason_player: Option<Player>,
        playerid: Option<Player>,
    ) {
        self.send_to_grave_by(targets, None, reason, reason_player, playerid);
    }

    /// Upstream: `field::send_to(card_set, reason_effect, ..., LOCATION_GRAVE, 0, POS_FACEUP)`.
    pub(crate) fn send_to_grave_by(
        &mut self,
        targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
        playerid: Option<Player>,
    ) {
        self.send_to_cards(
            targets,
            reason_effect,
            reason,
            reason_player,
            playerid,
            GRAVE,
            0,
            c::POS_FACEUP as u32,
            false,
        );
    }

    /// Upstream: `field::send_to(card_set, ...)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn send_to_cards(
        &mut self,
        mut targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
        playerid: Option<Player>,
        destination: u8,
        sequence: u32,
        position: u32,
        ignore: bool,
    ) {
        if destination == 0 {
            self.unsupported("sending to no location is not ported");
            return;
        }
        if u64::from(destination) & c::LOCATION_ONFIELD != 0 {
            return;
        }
        targets.sort_unstable();
        targets.dedup();
        for &id in &targets {
            let card = &mut self.cards[id.0 as usize];
            card.temp_reason = (card.reason, card.reason_effect, card.reason_player);
            card.reason = reason;
            card.reason_effect = reason_effect;
            card.reason_player = reason_player.map_or(crate::chain::PLAYER_NONE, Player::id);
            let mut p = playerid;
            // sent to the hand from the deck without a player: the hand of the controller
            if p.is_none()
                && destination == HAND
                && card.location == DECK
                && reason_player.is_some()
                && card.controller == reason_player
            {
                p = reason_player;
            }
            let p = p.unwrap_or(card.owner);
            if destination == GRAVE && card.location == crate::field::REMOVED {
                card.reason |= c::REASON_RETURN as u32;
            }
            let pos = if destination != crate::field::REMOVED && !ignore {
                c::POS_FACEUP as u32
            } else if position == 0 {
                card.position
            } else {
                position
            };
            card.sendto = SendToParam {
                player: Some(p),
                position: pos,
                location: destination,
                sequence,
                check_cb: false,
            };
        }
        self.proc
            .emplace(Unit::send_to(targets, reason_effect, reason, reason_player));
    }

    /// Upstream: `field::process(Processors::SendTo&)`, destination Graveyard. Every effect lookup
    /// the upstream makes (immunity, `EFFECT_CANNOT_TO_GRAVE`, replacement and redirect effects,
    /// continuous effects on the events) finds nothing: [`Duel::effect_is_supported`] admits no
    /// effect that could answer them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn send_to_unit(
        &mut self,
        targets: &mut Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
        selfdes: bool,
        cv: &mut Vec<CardId>,
        cvit: &mut usize,
        leave_field: &mut Vec<CardId>,
        leave_grave: &mut Vec<CardId>,
        detach: &mut Vec<CardId>,
        group: &mut Option<crate::ids::GroupId>,
        predirect: &mut Option<crate::ids::EffectId>,
        decktop: &mut [bool; 2],
        state: SendToStep,
    ) -> Flow {
        // the replace sub-units edit the shared group; this unit's list follows it
        if state != SendToStep::Begin {
            if let Some(g) = *group {
                *targets = self.groups[g.0 as usize].container.clone();
            }
        }
        // `PLAYER_SELFDES` is not a `Player`: a self-destroy keeps it for the group events
        let rp = if selfdes {
            c::PLAYER_SELFDES as u8
        } else {
            reason_player.map_or(crate::chain::PLAYER_NONE, Player::id)
        };
        let card_rp = |k: &crate::card::Card| k.reason_player;
        match state {
            SendToStep::Begin => {
                let mut kept = Vec::with_capacity(targets.len());
                for &id in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    let (dest, card_reason, card_re) = (
                        u64::from(card.sendto.location),
                        card.reason,
                        card.reason_effect,
                    );
                    let mut blocked = reason & c::REASON_RULE as u32 == 0
                        && (card.status & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP) as u32
                            != 0
                            || (card_reason
                                & (c::REASON_COST | c::REASON_SUMMON | c::REASON_MATERIAL) as u32
                                == 0
                                && !self.card_is_affected_by(id, card_re)));
                    if !blocked && reason & c::REASON_RULE as u32 == 0 {
                        let core_rp = self.core.reason_player;
                        blocked = !self.card_can_go_to(dest, id, core_rp, reason, card_re);
                    }
                    if blocked {
                        let card = &mut self.cards[id.0 as usize];
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                    } else {
                        kept.push(id);
                    }
                }
                *targets = kept;
                let g = self.new_event_group(targets.clone());
                *group = Some(g);
                if reason & c::REASON_RULE as u32 == 0 {
                    self.operation_replace(
                        c::EFFECT_SEND_REPLACE,
                        super::DestroyReplaceStep::Group,
                        g,
                    );
                }
                Flow::Next
            }
            SendToStep::Replace => {
                // `SendToReplace` per target
                let g = group.expect("a send to has a group by step 1");
                for &id in targets.iter() {
                    self.proc.emplace(Unit::SendToReplace {
                        group: g,
                        target: id,
                    });
                }
                Flow::Next
            }
            SendToStep::Check => {
                if targets.is_empty() {
                    self.set_returns_i32(0);
                    self.core.selection.operated_set.clear();
                    return Flow::Done;
                }
                let mut leave_p = Vec::new();
                for &id in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    if u64::from(card.location) & c::LOCATION_ONFIELD != 0
                        && card.status
                            & (c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32
                            == 0
                    {
                        let (e, r, p) = (card.reason_effect, card.reason, card_rp(card));
                        self.raise_single_event(
                            id,
                            None,
                            c::EVENT_LEAVE_FIELD_P as u32,
                            e,
                            r,
                            p,
                            0,
                            0,
                        );
                        leave_p.push(id);
                    }
                    if u64::from(self.cards[id.0 as usize].location) & c::LOCATION_ONFIELD != 0 {
                        self.card_record_previous(id);
                    }
                }
                if !leave_p.is_empty() {
                    self.raise_event_cards(
                        Some(leave_p),
                        c::EVENT_LEAVE_FIELD_P as u32,
                        reason_effect,
                        reason,
                        rp,
                        0,
                        0,
                    );
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SendToStep::Order => {
                *cv = targets.clone();
                if cv.len() > 1 {
                    cv.sort_by(|&a, &b| self.card_operation_less(a, b));
                }
                *decktop = [false; 2];
                if self.core.adjust.deck_reverse_check {
                    let mut d = [0i32; 2];
                    for p in 0..2 {
                        d[p] = self.field.players[p].main.len() as i32 - 1;
                    }
                    let mut sidx = d;
                    for &id in cv.iter() {
                        let k = &self.cards[id.0 as usize];
                        if k.location != DECK {
                            continue;
                        }
                        for p in 0..2usize {
                            if k.controller.is_some_and(|c| usize::from(c.id()) == p)
                                && k.sequence as i32 == sidx[p]
                            {
                                sidx[p] -= 1;
                            }
                        }
                    }
                    for p in 0..2usize {
                        if sidx[p] != d[p] && sidx[p] > 0 {
                            let ptop = self.field.players[p].main[sidx[p] as usize];
                            self.emit_deck_top_if_visible(p as u8, (d[p] - sidx[p]) as u32, ptop);
                        }
                    }
                }
                *cvit = 0;
                Flow::Next
            }
            SendToStep::Disable => {
                for &id in targets.iter() {
                    self.card_enable_field_effect(id, false);
                }
                self.adjust_disable_check_list();
                for &id in targets.iter() {
                    let card = &self.cards[id.0 as usize];
                    let mut dest = u64::from(card.sendto.location);
                    let check_cb = dest & c::LOCATION_GRAVE != 0
                        && self
                            .card_is_affected_by_effect(id, c::EFFECT_TO_GRAVE_REDIRECT_CB as u32)
                            .is_some();
                    let card = &self.cards[id.0 as usize];
                    let on_field = u64::from(card.location) & c::LOCATION_ONFIELD != 0
                        && card.status
                            & (c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32
                            == 0;
                    let (reason_now, loc_now) = (card.reason, u64::from(card.location));
                    let mut redirect = 0;
                    if on_field {
                        redirect = self.card_leave_field_redirect(id, reason_now);
                    }
                    if redirect != 0 {
                        let (loc, seq) = (redirect & 0xffff, redirect >> 16);
                        let card = &mut self.cards[id.0 as usize];
                        card.reason &= !(c::REASON_TEMPORARY as u32);
                        card.reason |= c::REASON_REDIRECT as u32;
                        card.sendto.location = loc as u8;
                        card.sendto.sequence = seq as u32;
                        dest = loc;
                        if dest == c::LOCATION_REMOVED {
                            if card.sendto.position & c::POS_FACEDOWN_ATTACK as u32 != 0 {
                                card.sendto.position = (card.sendto.position
                                    & !(c::POS_FACEDOWN_ATTACK as u32))
                                    | c::POS_FACEUP_ATTACK as u32;
                            }
                            if card.sendto.position & c::POS_FACEDOWN_DEFENSE as u32 != 0 {
                                card.sendto.position = (card.sendto.position
                                    & !(c::POS_FACEDOWN_DEFENSE as u32))
                                    | c::POS_FACEUP_DEFENSE as u32;
                            }
                        }
                    }
                    let reason_now = self.cards[id.0 as usize].reason;
                    let redirect = self.card_destination_redirect(id, dest, reason_now);
                    if redirect != 0 && loc_now != (redirect & 0xffff) {
                        let card = &mut self.cards[id.0 as usize];
                        card.reason |= c::REASON_REDIRECT as u32;
                        card.sendto.location = (redirect & 0xffff) as u8;
                        card.sendto.sequence = (redirect >> 16) as u32;
                    }
                    if check_cb {
                        self.cards[id.0 as usize].sendto.check_cb = true;
                    }
                }
                Flow::Next
            }
            SendToStep::Next => {
                if *cvit == cv.len() {
                    return Flow::goto(SendToStep::DeckTop);
                }
                let id = cv[*cvit];
                *predirect = None;
                if self.cards[id.0 as usize].sendto.check_cb {
                    *predirect =
                        self.card_is_affected_by_effect(id, c::EFFECT_TO_GRAVE_REDIRECT_CB as u32);
                }
                self.card_enable_field_effect(id, false);
                let card = &self.cards[id.0 as usize];
                if u64::from(card.data.card_type) & c::TYPE_TOKEN != 0 {
                    // a token leaves the game: moved to a zeroed location
                    emit!(self, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(card.data.code);
                        card.write_info_location(w);
                        w.u8(0).u8(0).u32(0).u32(0).u32(card.reason);
                    });
                    if !self.core.chains.current_chain.is_empty() {
                        self.core.chains.just_sent_cards.push(id);
                    }
                    let fieldid = self.field.next_field_id();
                    let card = &mut self.cards[id.0 as usize];
                    card.fieldid = fieldid;
                    card.fieldid_r = fieldid;
                    card.relate_effect.clear();
                    self.card_reset(id, c::RESET_LEAVE as u32, c::RESET_EVENT as u32);
                    self.unplace_card(id);
                    self.cards[id.0 as usize].status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                    leave_field.push(id);
                    *cvit += 1;
                    return Flow::goto(SendToStep::Next);
                }
                // an `EFFECT_TO_GRAVE_REDIRECT_CB` card may be placed in the Spell/Trap Zone instead
                let controller = self.cards[id.0 as usize]
                    .controller
                    .unwrap_or(self.cards[id.0 as usize].owner);
                if predirect.is_some()
                    && self
                        .useable_count_other(
                            Some(id),
                            controller.id(),
                            crate::field::SZONE,
                            controller.id(),
                            crate::zones::LOCATION_REASON_TOFIELD,
                            0xff,
                        )
                        .0
                        > 0
                {
                    self.proc.emplace(Unit::SelectEffectYesNo {
                        player: controller,
                        description: 97,
                        card: id,
                    });
                } else {
                    self.set_returns_i32(0);
                }
                Flow::Next
            }
            SendToStep::Verify => {
                if self.returns_i32() != 0 {
                    return Flow::Next;
                }
                let id = cv[*cvit];
                let card = &self.cards[id.0 as usize];
                let (dest, owner) = (
                    card.sendto.location,
                    card.sendto.player.expect("set by send_to"),
                );
                let oloc = card.location;
                let control = card
                    .overlay_target
                    .map_or(card.controller, |t| self.cards[t.0 as usize].controller)
                    .unwrap_or(card.owner);
                let hint = match dest {
                    GRAVE => timing::TOGRAVE,
                    HAND => timing::TOHAND,
                    DECK => timing::TODECK,
                    crate::field::REMOVED => timing::REMOVE,
                    _ => 0,
                };
                self.core.hint_timing[usize::from(control.id())] |= hint;
                if dest == HAND || dest == DECK {
                    self.cards[id.0 as usize].status &= !(c::STATUS_PROC_COMPLETE as u32);
                }
                let card = &self.cards[id.0 as usize];
                if card.controller != Some(owner) || card.location != dest {
                    let before = card.clone();
                    let seq = card.sendto.sequence;
                    self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                    if let Some(holder) = before.overlay_target {
                        if !detach.contains(&holder) {
                            detach.push(holder);
                            detach.sort_by_key(|h| h.0);
                        }
                        self.card_xyz_remove(holder, id);
                    }
                    self.move_card_public(owner, id, dest, seq);
                    if u64::from(self.cards[id.0 as usize].previous.location) == c::LOCATION_OVERLAY
                    {
                        self.cards[id.0 as usize].previous.controller = Some(control);
                    }
                    let position = self.cards[id.0 as usize].sendto.position;
                    self.cards[id.0 as usize].position = position;
                    let card = &self.cards[id.0 as usize];
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                        before.write_info_location(w);
                        card.write_info_location(w);
                        w.u32(card.reason);
                    });
                } else {
                    // `current.position = sendto_param.position` follows the move unconditionally
                    let position = self.cards[id.0 as usize].sendto.position;
                    self.cards[id.0 as usize].position = position;
                }
                if self.cards[id.0 as usize].location == DECK
                    && (self.core.adjust.deck_reversed
                        || self.cards[id.0 as usize].position == c::POS_FACEUP_DEFENSE as u32)
                {
                    decktop[usize::from(control.id())] = true;
                }
                self.cards[id.0 as usize].status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                if self.cards[id.0 as usize].status
                    & (c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32
                    != 0
                {
                    self.cards[id.0 as usize].status &=
                        !((c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32);
                    self.cards[id.0 as usize].previous.location = 0;
                } else if u64::from(oloc) & c::LOCATION_ONFIELD != 0 {
                    self.card_reset(id, c::RESET_LEAVE as u32, c::RESET_EVENT as u32);
                    leave_field.push(id);
                } else if oloc == GRAVE {
                    leave_grave.push(id);
                }
                *cvit += 1;
                Flow::goto(SendToStep::Next)
            }
            SendToStep::Zone => {
                // the Crystal Beast redirection: choose the Spell/Trap Zone
                let id = cv[*cvit];
                let controller = self.cards[id.0 as usize]
                    .controller
                    .unwrap_or(self.cards[id.0 as usize].owner);
                let (_, flag) = self.useable_count_other(
                    Some(id),
                    controller.id(),
                    crate::field::SZONE,
                    controller.id(),
                    crate::zones::LOCATION_REASON_TOFIELD,
                    0xff,
                );
                let flag = ((flag << 8) & 0xff00) | 0xffff_e0ff;
                let code = self.cards[id.0 as usize].data.code;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(controller.id())
                        .u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace {
                    player: controller,
                    flag,
                    count: 1,
                    disable_field: false,
                });
                Flow::Next
            }
            SendToStep::Move => {
                let id = cv[*cvit];
                let before = self.cards[id.0 as usize].clone();
                self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                let oloc = before.location;
                let controller = before.controller.unwrap_or(before.owner);
                let seq = u32::from(self.returns_byte(2));
                if let Some(holder) = before.overlay_target {
                    if !detach.contains(&holder) {
                        detach.push(holder);
                        detach.sort_by_key(|h| h.0);
                    }
                    self.card_xyz_remove(holder, id);
                }
                self.move_card_public(controller, id, crate::field::SZONE, seq);
                self.cards[id.0 as usize].position = c::POS_FACEUP as u32;
                let card = &self.cards[id.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                    before.write_info_location(w);
                    card.write_info_location(w);
                    w.u32(card.reason);
                });
                self.cards[id.0 as usize].status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                if self.cards[id.0 as usize].status
                    & (c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32
                    != 0
                {
                    self.cards[id.0 as usize].status &=
                        !((c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED) as u32);
                    self.cards[id.0 as usize].previous.location = 0;
                } else if u64::from(oloc) & c::LOCATION_ONFIELD != 0 {
                    self.card_reset(
                        id,
                        (c::RESET_LEAVE + c::RESET_MSCHANGE) as u32,
                        c::RESET_EVENT as u32,
                    );
                    self.card_clear_card_target(id);
                    leave_field.push(id);
                }
                let pe = predirect.expect("the Spell/Trap Zone choice follows a redirect effect");
                if self.effects[pe.0 as usize].operation != 0 {
                    let ev = crate::chain::TEvent {
                        event_cards: *group,
                        event_player: controller.id(),
                        event_value: 0,
                        reason: self.cards[id.0 as usize].reason,
                        reason_effect,
                        reason_player: controller.id(),
                        ..Default::default()
                    };
                    self.events.sub_solving_event.push(ev);
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: pe,
                        player: controller.id(),
                    });
                }
                *cvit += 1;
                Flow::goto(SendToStep::Next)
            }
            SendToStep::DeckTop => {
                if self.core.adjust.deck_reverse_check {
                    for p in 0..2usize {
                        if !decktop[p] {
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
                        self.emit_deck_top(p as u8, 0, ptop);
                    }
                }
                for &id in targets.iter() {
                    if u64::from(self.cards[id.0 as usize].data.card_type) & c::TYPE_TOKEN == 0 {
                        self.card_enable_field_effect(id, true);
                    }
                    let card = &self.cards[id.0 as usize];
                    let (nloc, token_removed) = (
                        card.location,
                        u64::from(card.data.card_type) & c::TYPE_TOKEN != 0
                            && card.sendto.location == crate::field::REMOVED,
                    );
                    let temporary = card.reason & c::REASON_TEMPORARY as u32 != 0;
                    if nloc == HAND {
                        self.card_reset(id, c::RESET_TOHAND as u32, c::RESET_EVENT as u32);
                    }
                    if nloc == DECK || nloc == crate::field::EXTRA {
                        self.card_reset(id, c::RESET_TODECK as u32, c::RESET_EVENT as u32);
                    }
                    if nloc == GRAVE {
                        self.card_reset(id, c::RESET_TOGRAVE as u32, c::RESET_EVENT as u32);
                    }
                    if nloc == crate::field::REMOVED || token_removed {
                        let which = if temporary {
                            c::RESET_TEMP_REMOVE
                        } else {
                            c::RESET_REMOVE
                        };
                        self.card_reset(id, which as u32, c::RESET_EVENT as u32);
                    }
                    self.card_refresh_disable_status(id);
                }
                for (list, code) in [
                    (leave_field.clone(), c::EVENT_LEAVE_FIELD),
                    (leave_grave.clone(), c::EVENT_LEAVE_GRAVE),
                ] {
                    for &id in &list {
                        let card = &self.cards[id.0 as usize];
                        let (e, r, p) = (card.reason_effect, card.reason, card_rp(card));
                        self.raise_single_event(id, None, code as u32, e, r, p, 0, 0);
                    }
                }
                if self.core.adjust.detach_event {
                    for &id in detach.iter() {
                        if u64::from(self.cards[id.0 as usize].location) & c::LOCATION_MZONE != 0 {
                            self.raise_single_event(
                                id,
                                None,
                                c::EVENT_DETACH_MATERIAL as u32,
                                reason_effect,
                                reason,
                                rp,
                                0,
                                0,
                            );
                        }
                    }
                }
                self.process_single_event();
                for (list, code) in [
                    (std::mem::take(leave_field), c::EVENT_LEAVE_FIELD),
                    (std::mem::take(leave_grave), c::EVENT_LEAVE_GRAVE),
                ] {
                    if !list.is_empty() {
                        self.raise_event_cards(
                            Some(list),
                            code as u32,
                            reason_effect,
                            reason,
                            rp,
                            0,
                            0,
                        );
                    }
                }
                let holders = std::mem::take(detach);
                if self.core.adjust.detach_event && !holders.is_empty() {
                    self.raise_event_cards(
                        Some(holders),
                        c::EVENT_DETACH_MATERIAL as u32,
                        reason_effect,
                        reason,
                        rp,
                        0,
                        0,
                    );
                }
                self.process_instant_event();
                self.adjust_instant();
                Flow::Next
            }
            SendToStep::Events => {
                let (mut tohand, mut todeck, mut tograve, mut remove) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let (mut discard, mut released, mut destroyed) =
                    (Vec::new(), Vec::new(), Vec::new());
                let (mut equipings, mut overlays) = (Vec::new(), Vec::new());
                for &id in targets.iter() {
                    if self.cards[id.0 as usize].equiping_target.is_some() {
                        self.card_unequip(id);
                    }
                    for equipc in self.cards[id.0 as usize].equiping_cards.clone() {
                        self.card_unequip(equipc);
                        if self.cards[equipc.0 as usize].location == crate::field::SZONE {
                            equipings.push(equipc);
                        }
                    }
                    self.card_clear_card_target(id);
                    let card = &self.cards[id.0 as usize];
                    let nloc = card.location;
                    let token_removed = u64::from(card.data.card_type) & c::TYPE_TOKEN != 0
                        && card.sendto.location == crate::field::REMOVED;
                    if nloc == HAND {
                        let foreign = card.controller != Some(card.owner);
                        if foreign {
                            self.add_hint_effect(id, 67, 0x1000 | 0x1fe_0000);
                        }
                        if !self.core.chains.current_chain.is_empty() {
                            // added to the hand by a resolving effect
                            let reset = (c::RESET_EVENT
                                | c::RESET_TOFIELD
                                | c::RESET_LEAVE
                                | c::RESET_TODECK
                                | c::RESET_TOHAND
                                | c::RESET_TEMP_REMOVE
                                | c::RESET_REMOVE
                                | c::RESET_TOGRAVE
                                | c::RESET_TURN_SET
                                | c::RESET_CHAIN) as u32;
                            self.add_hint_effect(id, 225, reset);
                        }
                    }
                    let card = &self.cards[id.0 as usize];
                    let (e, r, p) = (card.reason_effect, card.reason, card_rp(card));
                    if nloc == HAND {
                        tohand.push(id);
                        self.raise_single_event(id, None, c::EVENT_TO_HAND as u32, e, r, p, 0, 0);
                    }
                    if nloc == DECK || nloc == crate::field::EXTRA {
                        todeck.push(id);
                        self.raise_single_event(id, None, c::EVENT_TO_DECK as u32, e, r, p, 0, 0);
                    }
                    if nloc == GRAVE && r & c::REASON_RETURN as u32 == 0 {
                        tograve.push(id);
                        self.raise_single_event(id, None, c::EVENT_TO_GRAVE as u32, e, r, p, 0, 0);
                    }
                    if nloc == crate::field::REMOVED || token_removed {
                        remove.push(id);
                        self.raise_single_event(id, None, c::EVENT_REMOVE as u32, e, r, p, 0, 0);
                    }
                    if r & c::REASON_DISCARD as u32 != 0 {
                        discard.push(id);
                        self.raise_single_event(id, None, c::EVENT_DISCARD as u32, e, r, p, 0, 0);
                    }
                    if r & c::REASON_RELEASE as u32 != 0 {
                        released.push(id);
                        self.raise_single_event(id, None, c::EVENT_RELEASE as u32, e, r, p, 0, 0);
                    }
                    if r & c::REASON_DESTROY as u32 != 0 && r & c::REASON_BATTLE as u32 == 0 {
                        destroyed.push(id);
                        self.raise_single_event(id, None, c::EVENT_DESTROYED as u32, e, r, p, 0, 0);
                    }
                    overlays.extend(self.cards[id.0 as usize].xyz_materials.clone());
                    self.raise_single_event(id, None, c::EVENT_MOVE as u32, e, r, p, 0, 0);
                }
                for (list, code) in [
                    (tohand, c::EVENT_TO_HAND),
                    (todeck, c::EVENT_TO_DECK),
                    (tograve, c::EVENT_TO_GRAVE),
                    (remove, c::EVENT_REMOVE),
                    (discard, c::EVENT_DISCARD),
                    (released, c::EVENT_RELEASE),
                    (destroyed, c::EVENT_DESTROYED),
                ] {
                    if !list.is_empty() {
                        self.raise_event_cards(
                            Some(list),
                            code as u32,
                            reason_effect,
                            reason,
                            rp,
                            0,
                            0,
                        );
                    }
                }
                self.raise_event_cards(
                    Some(targets.clone()),
                    c::EVENT_MOVE as u32,
                    reason_effect,
                    reason,
                    rp,
                    0,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                if !equipings.is_empty() {
                    equipings.sort_unstable();
                    equipings.dedup();
                    self.destroy_cards(
                        equipings,
                        None,
                        (c::REASON_RULE | c::REASON_LOST_TARGET) as u32,
                        crate::chain::PLAYER_NONE,
                        0,
                    );
                }
                if !overlays.is_empty() {
                    overlays.sort_unstable();
                    overlays.dedup();
                    self.send_to_grave(
                        overlays,
                        (c::REASON_RULE | c::REASON_LOST_TARGET) as u32,
                        None,
                        None,
                    );
                }
                self.adjust_instant();
                Flow::Next
            }
            SendToStep::Report => {
                self.core.selection.operated_set = targets.clone();
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
            SendToStep::Finish => Flow::Next, // resets and effect-bearing sub-steps only matter with effects
        }
    }

    /// A client-hint effect (code 0) on a card. Upstream: `new_effect` with `EFFECT_FLAG_CLIENT_HINT`
    /// as built by the `SendTo` unit.
    pub(crate) fn add_hint_effect(&mut self, card: CardId, description: u64, reset_flag: u32) {
        let mut e = crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
        e.kind = u16::try_from(c::EFFECT_TYPE_SINGLE).expect("fits");
        e.flag[0] = 0x0000_0400 | 0x0400_0000; // CANNOT_DISABLE | CLIENT_HINT
        e.description = description;
        e.reset_flag = reset_flag;
        self.effects.push(e);
        self.register_pushed_effect();
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(card, id)
            .expect("a hint effect is always registrable");
    }

    /// Upstream: `field::process(Processors::DiscardDeck&)`. The destination is the Graveyard unless a
    /// `EFFECT_TO_GRAVE_REDIRECT` effect (Different Dimension Ground, Macro Cosmos...) sends the card elsewhere.
    /// `GLOBALFLAG_DECK_REVERSE_CHECK` is refused by the support gate.
    pub(super) fn discard_deck_unit(
        &mut self,
        player: Player,
        count: u16,
        reason: u32,
        state: DiscardDeckStep,
    ) -> Flow {
        let p = usize::from(player.id());
        match state {
            DiscardDeckStep::Check => {
                if !self
                    .filter_player_effect(player.id(), c::EFFECT_CANNOT_DISCARD_DECK)
                    .is_empty()
                {
                    self.core.selection.operated_set.clear();
                    self.set_returns_i32(0);
                    return Flow::Done;
                }
                let (effect, rp) = (self.core.reason_effect, self.core.reason_player);
                let top: Vec<CardId> = self.field.players[p]
                    .main
                    .iter()
                    .rev()
                    .take(usize::from(count))
                    .copied()
                    .collect();
                for id in top {
                    let card = &mut self.cards[id.0 as usize];
                    card.sendto.location = GRAVE;
                    card.reason_effect = effect;
                    card.reason_player = rp;
                    card.reason = reason;
                    let redirect =
                        self.card_destination_redirect(id, c::LOCATION_GRAVE, reason) & 0xffff;
                    if redirect != 0 {
                        self.cards[id.0 as usize].sendto.location = redirect as u8;
                    }
                }
                if self.core.adjust.deck_reverse_check
                    && self.field.players[p].main.len() > usize::from(count)
                {
                    let ptop = self.field.players[p].main
                        [self.field.players[p].main.len() - 1 - usize::from(count)];
                    self.emit_deck_top_if_visible(player.id(), u32::from(count), ptop);
                }
                Flow::Next
            }
            DiscardDeckStep::Discard => {
                let (mut tohand, mut todeck, mut tograve, mut removed, mut discarded) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for _ in 0..count {
                    let Some(&id) = self.field.players[p].main.last() else {
                        break;
                    };
                    let dest = self.cards[id.0 as usize].sendto.location;
                    if dest == GRAVE {
                        self.card_reset(id, c::RESET_TOGRAVE as u32, c::RESET_EVENT as u32);
                    } else if dest == HAND {
                        self.card_reset(id, c::RESET_TOHAND as u32, c::RESET_EVENT as u32);
                        self.cards[id.0 as usize].status &= !(c::STATUS_PROC_COMPLETE as u32);
                    } else if dest == DECK {
                        self.card_reset(id, c::RESET_TODECK as u32, c::RESET_EVENT as u32);
                        self.cards[id.0 as usize].status &= !(c::STATUS_PROC_COMPLETE as u32);
                    } else if dest == crate::field::REMOVED {
                        let which =
                            if self.cards[id.0 as usize].reason & c::REASON_TEMPORARY as u32 != 0 {
                                c::RESET_TEMP_REMOVE
                            } else {
                                c::RESET_REMOVE
                            };
                        self.card_reset(id, which as u32, c::RESET_EVENT as u32);
                    }
                    let before = self.cards[id.0 as usize].clone();
                    self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
                    self.card_enable_field_effect(id, false);
                    self.card_cancel_field_effect(id);
                    if !self.core.chains.current_chain.is_empty() {
                        self.core.chains.just_sent_cards.push(id);
                    }
                    let owner = self.cards[id.0 as usize].owner;
                    // upstream pops the deck directly (no `remove_card`), so no shuffle is requested
                    let check = self.core.adjust.shuffle_deck_check[p];
                    self.move_card_public(owner, id, dest, 0);
                    self.core.adjust.shuffle_deck_check[p] = check;
                    self.card_enable_field_effect(id, true);
                    self.cards[id.0 as usize].position = c::POS_FACEUP as u32;
                    let card = &self.cards[id.0 as usize];
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                        before.write_info_location(w);
                        card.write_info_location(w);
                        w.u32(card.reason);
                    });
                    if dest == HAND {
                        if self.cards[id.0 as usize].controller
                            != Some(self.cards[id.0 as usize].owner)
                        {
                            self.add_hint_effect(id, 67, 0x1000 | 0x1fe_0000);
                        }
                        if !self.core.chains.current_chain.is_empty() {
                            let reset = (c::RESET_EVENT
                                | c::RESET_TOFIELD
                                | c::RESET_LEAVE
                                | c::RESET_TODECK
                                | c::RESET_TOHAND
                                | c::RESET_TEMP_REMOVE
                                | c::RESET_REMOVE
                                | c::RESET_TOGRAVE
                                | c::RESET_TURN_SET
                                | c::RESET_CHAIN) as u32;
                            self.add_hint_effect(id, 225, reset);
                        }
                    }
                    let card = &self.cards[id.0 as usize];
                    let (e, r, rp) = (card.reason_effect, card.reason, card.reason_player);
                    let code = if dest == HAND {
                        tohand.push(id);
                        Some(c::EVENT_TO_HAND)
                    } else if dest == DECK || dest == crate::field::EXTRA {
                        todeck.push(id);
                        Some(c::EVENT_TO_DECK)
                    } else if dest == GRAVE {
                        tograve.push(id);
                        Some(c::EVENT_TO_GRAVE)
                    } else if dest == crate::field::REMOVED {
                        removed.push(id);
                        Some(c::EVENT_REMOVE)
                    } else {
                        None
                    };
                    if let Some(code) = code {
                        self.raise_single_event(id, None, code as u32, e, r, rp, 0, 0);
                    }
                    self.raise_single_event(id, None, c::EVENT_MOVE as u32, e, r, rp, 0, 0);
                    discarded.push(id);
                }
                let (effect, rp) = (self.core.reason_effect, self.core.reason_player);
                for (list, code) in [
                    (tohand, c::EVENT_TO_HAND),
                    (todeck, c::EVENT_TO_DECK),
                    (tograve, c::EVENT_TO_GRAVE),
                    (removed, c::EVENT_REMOVE),
                ] {
                    if !list.is_empty() {
                        self.raise_event_cards(Some(list), code as u32, effect, reason, rp, 0, 0);
                    }
                }
                self.raise_event_cards(
                    Some(discarded.clone()),
                    c::EVENT_MOVE as u32,
                    effect,
                    reason,
                    rp,
                    0,
                    0,
                );
                self.core.selection.discarded_set = discarded;
                self.process_single_event();
                self.process_instant_event();
                self.adjust_instant();
                Flow::Next
            }
            DiscardDeckStep::Finish => {
                self.core.selection.operated_set =
                    std::mem::take(&mut self.core.selection.discarded_set);
                self.set_returns_i32(
                    i32::try_from(self.core.selection.operated_set.len()).unwrap_or(i32::MAX),
                );
                Flow::Done
            }
        }
    }

    /// Upstream: `field::release(card_set, reason_effect, reason, reason_player)`.
    pub(crate) fn release(
        &mut self,
        mut targets: Vec<CardId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
    ) {
        targets.sort_unstable();
        for &id in &targets {
            let card = &mut self.cards[id.0 as usize];
            card.temp_reason = (card.reason, card.reason_effect, card.reason_player);
            card.reason = reason;
            card.reason_effect = reason_effect;
            card.reason_player = reason_player.map_or(crate::chain::PLAYER_NONE, Player::id);
            card.sendto = SendToParam {
                player: Some(card.owner),
                position: c::POS_FACEUP as u32,
                location: GRAVE,
                sequence: 0,
                check_cb: false,
            };
        }
        self.proc.emplace(Unit::Release {
            targets,
            group: None,
            reason_effect,
            reason,
            reason_player,
        });
    }

    /// Upstream: `field::is_player_can_release`.
    pub(crate) fn player_can_release(
        &mut self,
        player: u8,
        card: CardId,
        reason: u32,
        reason_effect: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::effects::CArg;
        for eff in self.filter_player_effect(player, c::EFFECT_CANNOT_RELEASE) {
            let target = self.effects[eff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [
                CArg::Effect(Some(eff)),
                CArg::Card(card),
                CArg::Int(i64::from(player)),
                CArg::Int(i64::from(reason)),
                CArg::Effect(reason_effect),
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        true
    }

    /// The card-state checks shared by `is_releasable_by_summon` and `is_releasable_by_nonsummon`.
    fn card_release_state_ok(&self, id: CardId) -> bool {
        let card = &self.cards[id.0 as usize];
        card.status & c::STATUS_SUMMONING as u32 == 0
            && card.overlay_target.is_none()
            && card.location & (GRAVE | crate::field::REMOVED) == 0
    }

    /// Upstream: `card::is_releasable_by_summon`.
    pub(crate) fn card_is_releasable_by_summon(
        &mut self,
        id: CardId,
        player: u8,
        pcard: Option<CardId>,
    ) -> bool {
        if !self.card_release_state_ok(id) {
            return false;
        }
        let reason_effect = self.core.reason_effect;
        if !self.player_can_release(player, id, c::REASON_SUMMON as u32, reason_effect) {
            return false;
        }
        let blocked = match pcard {
            Some(p) => self
                .card_is_affected_by_effect_for(id, c::EFFECT_UNRELEASABLE_SUM as u32, p)
                .is_some(),
            None => self
                .card_is_affected_by_effect(id, c::EFFECT_UNRELEASABLE_SUM as u32)
                .is_some(),
        };
        if blocked {
            return false;
        }
        match pcard {
            Some(p) => self
                .card_is_affected_by_effect_for(p, c::EFFECT_TRIBUTE_LIMIT as u32, id)
                .is_none(),
            None => true,
        }
    }

    /// Upstream: `card::is_releasable_by_nonsummon`.
    pub(crate) fn card_is_releasable_by_nonsummon(
        &mut self,
        id: CardId,
        player: u8,
        reason: u32,
    ) -> bool {
        if !self.card_release_state_ok(id) {
            return false;
        }
        let card = &self.cards[id.0 as usize];
        if card.location == HAND
            && u64::from(card.data.card_type) & (c::TYPE_SPELL | c::TYPE_TRAP) != 0
        {
            return false;
        }
        let reason_effect = self.core.reason_effect;
        self.player_can_release(player, id, reason, reason_effect)
            && self
                .card_is_affected_by_effect(id, c::EFFECT_UNRELEASABLE_NONSUM as u32)
                .is_none()
    }

    /// Upstream: `card::is_releasable_by_effect`.
    pub(crate) fn card_is_releasable_by_effect(
        &mut self,
        id: CardId,
        player: u8,
        effect: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::effects::CArg;
        let Some(effect) = effect else { return true };
        for peff in self.card_filter_effect(id, c::EFFECT_UNRELEASABLE_EFFECT as u32, false) {
            if self.effect_check_value_condition(
                peff,
                &[
                    CArg::Effect(Some(effect)),
                    CArg::Int(i64::from(player)),
                    CArg::Card(id),
                ],
            ) {
                return false;
            }
        }
        true
    }

    fn card_is_releasable(&mut self, id: CardId, player: u8, by_summon: bool, reason: u32) -> bool {
        if by_summon {
            let pcard = self.cards[id.0 as usize].reason_card;
            self.card_is_releasable_by_summon(id, player, pcard)
        } else {
            self.card_is_releasable_by_nonsummon(id, player, reason)
        }
    }

    /// Upstream: `field::process(Processors::Release&)`. `EFFECT_RELEASE_REPLACE` and `EFFECT_SEND_REPLACE`
    /// effects are refused by the support gate, so `operation_replace` finds nothing.
    pub(super) fn release_unit(
        &mut self,
        targets: &mut Vec<CardId>,
        group: &mut Option<crate::ids::GroupId>,
        reason_effect: Option<crate::ids::EffectId>,
        reason: u32,
        reason_player: Option<Player>,
        state: ReleaseStep,
    ) -> Flow {
        let rp_id = reason_player.map_or(c::PLAYER_NONE as u8, Player::id);
        // the replace sub-units edit the shared group; this unit's list follows it
        if state != ReleaseStep::Begin {
            if let Some(g) = *group {
                *targets = self.groups[g.0 as usize].container.clone();
            }
        }
        match state {
            ReleaseStep::Begin => {
                let mut kept = Vec::with_capacity(targets.len());
                for &id in targets.iter() {
                    let (status, cur_reason) = (
                        self.cards[id.0 as usize].status,
                        self.cards[id.0 as usize].reason,
                    );
                    let blocked = status & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP) as u32
                        != 0
                        || (reason & c::REASON_SUMMON as u32 != 0
                            && !self.card_is_releasable(id, rp_id, true, reason))
                        || (cur_reason
                            & (c::REASON_RULE | c::REASON_SUMMON | c::REASON_COST) as u32
                            == 0
                            && (!self
                                .card_is_affected_by(id, self.cards[id.0 as usize].reason_effect)
                                || !self.card_is_releasable(id, rp_id, false, reason)));
                    if blocked {
                        let card = &mut self.cards[id.0 as usize];
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                    } else {
                        kept.push(id);
                    }
                }
                *targets = kept;
                let g = self.new_event_group(targets.clone());
                *group = Some(g);
                if reason & c::REASON_RULE as u32 == 0 {
                    self.operation_replace(
                        c::EFFECT_RELEASE_REPLACE,
                        super::DestroyReplaceStep::Group,
                        g,
                    );
                }
                Flow::Next
            }
            ReleaseStep::Replace => {
                let g = group.expect("step 0 made the group");
                for &id in targets.iter() {
                    self.proc.emplace(Unit::ReleaseReplace {
                        group: g,
                        target: id,
                    });
                }
                Flow::Next
            }
            ReleaseStep::Check => {
                if targets.is_empty() {
                    self.set_returns_i32(0);
                    self.core.selection.operated_set.clear();
                    return Flow::Done;
                }
                let mut cv = targets.clone();
                cv.sort_by(|&a, &b| self.card_operation_less(a, b));
                for id in cv {
                    let card = &mut self.cards[id.0 as usize];
                    if card.location & (GRAVE | crate::field::REMOVED) != 0 {
                        (card.reason, card.reason_effect, card.reason_player) = card.temp_reason;
                        targets.retain(|&t| t != id);
                        continue;
                    }
                    card.reason |= c::REASON_RELEASE as u32;
                }
                self.adjust_instant();
                Flow::Next
            }
            ReleaseStep::Cost => {
                for e in self.core.selection.dec_count_reserve.clone() {
                    let code = self
                        .effect_get_handler(e)
                        .map_or(0, |h| self.cards[h.0 as usize].data.code);
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_CARD as u8)
                            .u8(0)
                            .u64(u64::from(code));
                    });
                }
                let g = self.new_event_group(targets.clone());
                self.operation_replace(c::EFFECT_SEND_REPLACE, super::DestroyReplaceStep::Group, g);
                let mut unit = Unit::send_to(
                    targets.clone(),
                    reason_effect,
                    reason | c::REASON_RELEASE as u32,
                    reason_player,
                );
                if let Unit::SendTo { group, .. } = &mut unit {
                    *group = Some(g);
                }
                self.proc
                    .emplace_at(unit, super::Step::index(super::SendToStep::Replace));
                Flow::Next
            }
            ReleaseStep::Send => {
                for e in std::mem::take(&mut self.core.selection.dec_count_reserve) {
                    self.effect_dec_count(e, crate::chain::PLAYER_NONE);
                }
                self.core.selection.operated_set = targets.clone();
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
            ReleaseStep::Finish => Flow::Next,
        }
    }

    /// Upstream: `field::process(Processors::SelectTribute&)` over `core.selection.release_cards`, `release_cards_ex` (`EFFECT_EXTRA_RELEASE`,
    /// always chosen) and `release_cards_ex_oneof` (`EFFECT_EXTRA_RELEASE_SUM`, at most one, its count limit spent on completion).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_tribute(
        &mut self,
        player: Player,
        cancelable: bool,
        min: u8,
        max: u8,
        zone: u32,
        target: Option<CardId>,
        toplayer: u8,
        must: &mut Vec<CardId>,
        extra_release_effect: &mut Option<crate::ids::EffectId>,
        state: SelectTributeStep,
    ) -> Flow {
        let reason = crate::zones::LOCATION_REASON_TOFIELD;
        let hint = |this: &mut Self| {
            emit!(this, |w| {
                w.u8(c::MSG_HINT as u8)
                    .u8(c::HINT_SELECTMSG as u8)
                    .u8(player.id())
                    .u64(500);
            });
        };
        let (omin, omax) = (u32::from(min), u32::from(max));
        match state {
            SelectTributeStep::Plan => {
                self.core.selection.operated_set.clear();
                let zone =
                    zone & 0x1f & self.forced_zones(target, toplayer, MZONE, player.id(), reason);
                let (ct, _) =
                    self.tofield_count(target, toplayer, MZONE, player.id(), reason, zone);
                if ct > 0 {
                    hint(self);
                    if self.core.selection.release_cards_ex.len()
                        + self.core.selection.release_cards_ex_oneof.len()
                        == 0
                    {
                        self.core.selection.select_cards =
                            self.core.selection.release_cards.clone();
                        self.proc.emplace(Unit::SelectTributeP {
                            player,
                            cancelable,
                            min,
                            max,
                        });
                        return Flow::Done;
                    }
                    if self.core.selection.release_cards_ex.len() >= usize::from(max) {
                        self.core.selection.select_cards =
                            self.core.selection.release_cards_ex.clone();
                        self.proc.emplace(Unit::SelectTributeP {
                            player,
                            cancelable,
                            min,
                            max,
                        });
                        return Flow::Done;
                    }
                }
                Flow::Next
            }
            SelectTributeStep::Choose => {
                let zone =
                    zone & 0x1f & self.forced_zones(target, toplayer, MZONE, player.id(), reason);
                let (ct, _) =
                    self.tofield_count(target, toplayer, MZONE, player.id(), reason, zone);
                let mut mustset = Vec::new();
                let mut rmax = 0u32;
                for &id in &self.core.selection.release_cards {
                    let k = &self.cards[id.0 as usize];
                    if u64::from(k.location) == c::LOCATION_MZONE
                        && k.controller.is_some_and(|q| q.id() == toplayer)
                        && (zone >> k.sequence) & 1 != 0
                        && ct <= 0
                    {
                        mustset.push(id);
                    }
                    rmax += k.release_param;
                }
                hint(self);
                if self.core.selection.release_cards_ex.is_empty()
                    && self.core.selection.release_cards_ex_oneof.is_empty()
                    && omin > rmax
                {
                    if rmax > 0 {
                        self.core.selection.select_cards =
                            self.core.selection.release_cards.clone();
                    }
                    self.proc.emplace(Unit::SelectTributeP {
                        player,
                        cancelable,
                        min,
                        max,
                    });
                    return Flow::Done;
                }
                let force = !mustset.is_empty();
                self.core.selection.select_cards.clear();
                self.core.selection.unselect_cards.clear();
                let (release, ex) = (
                    self.core.selection.release_cards.clone(),
                    self.core.selection.release_cards_ex.clone(),
                );
                self.core
                    .selection
                    .release_cards_ex_oneof
                    .retain(|id| !release.contains(id) && !ex.contains(id));
                if (omax as u64).wrapping_sub(ex.len() as u64) == 1 && force {
                    self.core
                        .selection
                        .select_cards
                        .extend(mustset.iter().copied());
                    self.core.selection.select_cards.extend(ex.iter().copied());
                } else if omax <= 1 && force {
                    self.core
                        .selection
                        .select_cards
                        .extend(mustset.iter().copied());
                } else {
                    self.core.selection.select_cards.extend(release);
                    self.core.selection.select_cards.extend(ex);
                    self.core
                        .selection
                        .select_cards
                        .extend(self.core.selection.release_cards_ex_oneof.clone());
                }
                self.proc.emplace(Unit::SelectUnselectCard {
                    player,
                    cancelable,
                    min: u16::from(min),
                    max: u16::from(max),
                    finishable: false,
                });
                *must = mustset;
                Flow::goto(SelectTributeStep::Settle)
            }
            SelectTributeStep::Confirm => {
                let operated = self.core.selection.operated_set.clone();
                let rmin = operated.len() as u32;
                let rmax: u32 = operated
                    .iter()
                    .map(|&id| self.cards[id.0 as usize].release_param)
                    .sum();
                let (mut nmin, mut nmax) = (omin, omax);
                nmin = if rmax > nmin { 0 } else { nmin - rmax };
                nmax = if rmin > nmax { 0 } else { nmax - rmin };
                let mut force = !must.is_empty();
                if must.iter().any(|id| operated.contains(id)) {
                    force = false;
                }
                let pending = |ids: &[CardId]| -> Vec<CardId> {
                    ids.iter()
                        .copied()
                        .filter(|id| !operated.contains(id))
                        .collect()
                };
                let exsize = pending(&self.core.selection.release_cards_ex).len() as i32;
                self.core.selection.select_cards.clear();
                self.core.selection.unselect_cards.clear();
                if nmax as i32 - exsize == 1 && force {
                    self.core.selection.select_cards.extend(pending(must));
                    self.core
                        .selection
                        .select_cards
                        .extend(pending(&self.core.selection.release_cards_ex));
                } else if nmax <= 1 && force {
                    self.core
                        .selection
                        .select_cards
                        .extend(must.iter().copied());
                } else if exsize != 0 && exsize == nmax as i32 {
                    self.core
                        .selection
                        .select_cards
                        .extend(pending(&self.core.selection.release_cards_ex));
                } else {
                    self.core
                        .selection
                        .select_cards
                        .extend(pending(&self.core.selection.release_cards));
                    self.core
                        .selection
                        .select_cards
                        .extend(pending(&self.core.selection.release_cards_ex));
                    if extra_release_effect.is_none() {
                        self.core
                            .selection
                            .select_cards
                            .extend(pending(&self.core.selection.release_cards_ex_oneof));
                    }
                }
                let canc = rmin == 0 && cancelable;
                let finishable = nmin == 0 && !force && exsize == 0;
                self.core.selection.unselect_cards = operated;
                hint(self);
                self.proc.emplace(Unit::SelectUnselectCard {
                    player,
                    cancelable: canc,
                    min: u16::from(min),
                    max: u16::from(max),
                    finishable,
                });
                Flow::Next
            }
            SelectTributeStep::Settle => {
                if self.return_cards.canceled && self.core.selection.operated_set.is_empty() {
                    return Flow::Done;
                }
                if !self.return_cards.canceled {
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
                            *extra_release_effect = None;
                        }
                    } else {
                        self.core.selection.operated_set.push(pick);
                        self.core.selection.operated_set.sort_unstable();
                        if in_oneof {
                            *extra_release_effect = self.card_is_affected_by_effect(
                                pick,
                                c::EFFECT_EXTRA_RELEASE_SUM as u32,
                            );
                        }
                    }
                }
                let rmin = self.core.selection.operated_set.len() as u32;
                let rmax: u32 = self
                    .core
                    .selection
                    .operated_set
                    .iter()
                    .map(|&id| self.cards[id.0 as usize].release_param)
                    .sum();
                let nmin = if rmax > omin { 0 } else { omin - rmax };
                let nmax = if rmin > omax { 0 } else { omax - rmin };
                if (self.return_cards.canceled && nmin == 0) || nmax == 0 {
                    self.return_cards = ReturnCards::default();
                    self.return_cards.list = self.core.selection.operated_set.clone();
                    if let Some(e) = *extra_release_effect {
                        self.effect_dec_count(e, crate::chain::PLAYER_NONE);
                    }
                    return Flow::Done;
                }
                Flow::goto(SelectTributeStep::Confirm)
            }
        }
    }

    /// Upstream: `field::process(Processors::SelectTributeP&)`; every tribute counts once.
    pub(super) fn select_tribute_p(
        &mut self,
        player: Player,
        cancelable: bool,
        min: &mut u8,
        max: &mut u8,
        state: PromptState,
    ) -> Flow {
        if state == PromptState::Ask {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if *max == 0 || self.core.selection.select_cards.is_empty() {
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(player.id())
                        .u64(0);
                });
                return Flow::Done;
            }
            let total = u8::try_from(
                self.core
                    .selection
                    .select_cards
                    .iter()
                    .map(|&id| self.cards[id.0 as usize].release_param)
                    .sum::<u32>(),
            )
            .unwrap_or(u8::MAX);
            *max = (*max).min(5).min(total);
            *min = (*min).min(*max);
            let mut cards = std::mem::take(&mut self.core.selection.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let (mn, mx) = (u32::from(*min), u32::from(*max));
            let infos = &self.cards;
            emit!(self, |w| {
                w.u8(c::MSG_SELECT_TRIBUTE as u8)
                    .u8(player.id())
                    .u8(u8::from(cancelable || mn == 0))
                    .u32(mn)
                    .u32(mx)
                    .u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code)
                        .u8(card.controller.map_or(2, |p| p.id()))
                        .u8(card.location)
                        .u32(card.sequence)
                        .u8(card.release_param as u8);
                }
            });
            self.core.selection.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit!(this, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            Flow::Next
        };
        if !self.parse_response_cards(cancelable || *min == 0) {
            return retry(self);
        }
        if self.return_cards.canceled {
            return Flow::Done;
        }
        let n = self.return_cards.list.len();
        let tt: u32 = self
            .return_cards
            .list
            .iter()
            .map(|&id| self.cards[id.0 as usize].release_param)
            .sum();
        if n > usize::from(*max) || tt < u32::from(*min) {
            return retry(self);
        }
        Flow::Done
    }
}

impl Duel {
    /// Upstream: `card::leave_field_redirect(reason)`: the location (with the deck sequence in the high half) an
    /// `EFFECT_LEAVE_FIELD_REDIRECT` effect sends the card to, or 0.
    pub(crate) fn card_leave_field_redirect(&mut self, card: CardId, reason: u32) -> u64 {
        use crate::processor::restrict::Dest;
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_TOKEN != 0 {
            return 0;
        }
        let mut redirects = 0u64;
        for e in self.card_filter_effect(card, c::EFFECT_LEAVE_FIELD_REDIRECT as u32, false) {
            let redirect = self.effect_get_value(e, Some(card), &[i64::from(reason)]) as u64;
            let p = self.effect_handler_player(e);
            let ef = c::REASON_EFFECT as u32;
            if redirect & c::LOCATION_HAND != 0
                && self.card_capable_send_to(Dest::Hand, card, p, ef, Some(e))
            {
                redirects |= redirect;
            } else if redirect & c::LOCATION_DECK != 0
                && self.card_capable_send_to(Dest::Deck, card, p, ef, Some(e))
            {
                redirects |= redirect;
            } else if redirect & c::LOCATION_REMOVED != 0
                && self.card_removeable(card, p, c::POS_FACEUP as u32, ef, Some(e))
            {
                redirects |= redirect;
            }
        }
        if redirects & c::LOCATION_REMOVED != 0 {
            return c::LOCATION_REMOVED;
        }
        if redirects & c::LOCATION_DECK != 0 {
            if redirects & c::LOCATION_DECKBOT == c::LOCATION_DECKBOT {
                return c::LOCATION_DECKBOT;
            }
            if redirects & c::LOCATION_DECKSHF == c::LOCATION_DECKSHF {
                return c::LOCATION_DECKSHF;
            }
            return c::LOCATION_DECK;
        }
        if redirects & c::LOCATION_HAND != 0 {
            return c::LOCATION_HAND;
        }
        0
    }

    /// Upstream: `card::destination_redirect(destination, reason)`.
    pub(crate) fn card_destination_redirect(
        &mut self,
        card: CardId,
        dest: u64,
        reason: u32,
    ) -> u64 {
        use crate::processor::restrict::Dest;
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_TOKEN != 0 {
            return 0;
        }
        let code = match dest {
            c::LOCATION_HAND => c::EFFECT_TO_HAND_REDIRECT,
            c::LOCATION_DECK => c::EFFECT_TO_DECK_REDIRECT,
            c::LOCATION_GRAVE => c::EFFECT_TO_GRAVE_REDIRECT,
            c::LOCATION_REMOVED => c::EFFECT_REMOVE_REDIRECT,
            _ => return 0,
        };
        for e in self.card_filter_effect(card, code as u32, false) {
            let redirect = self.effect_get_value(e, Some(card), &[i64::from(reason)]) as u64;
            let p = self.effect_handler_player(e);
            let ef = c::REASON_EFFECT as u32;
            if redirect & c::LOCATION_HAND != 0
                && self.card_capable_send_to(Dest::Hand, card, p, ef, Some(e))
            {
                return redirect;
            }
            if redirect & c::LOCATION_DECK != 0
                && self.card_capable_send_to(Dest::Deck, card, p, ef, Some(e))
            {
                return redirect;
            }
            if redirect & c::LOCATION_REMOVED != 0
                && self.card_removeable(card, p, c::POS_FACEUP as u32, ef, Some(e))
            {
                return redirect;
            }
            if redirect & c::LOCATION_GRAVE != 0
                && self.card_capable_send_to(Dest::Grave, card, p, ef, Some(e))
            {
                return redirect;
            }
        }
        0
    }
}

/// Whether a `SelectSum` answer is acceptable (`field::process(SelectSum)`): `params` are the sum values of the forced cards
/// followed by the `chosen` cards (low half and high half are the two values a card can count as), `acc` the target.
/// With `max != 0` the sum must be reached exactly with `min..=max` chosen cards; with `max == 0` it must be reached
/// by the chosen cards and no card may be superfluous.
pub(crate) fn sum_selection_ok(
    params: &[u32],
    chosen: usize,
    acc: i32,
    min: i32,
    max: i32,
) -> bool {
    let mcount = params.len() - chosen;
    if max != 0 {
        let tot = chosen as i32;
        return !(tot < min
            || tot > max
            || !crate::api::Duel::select_sum_check1(params, chosen + mcount, 0, acc));
    }
    let (mut sum, mut mx, mut mn) = (0i32, 0i32, 0x7fff_ffffi32);
    for op in params {
        let (o1, o2) = ((op & 0xffff) as i32, (op >> 16) as i32);
        let ms = if o2 != 0 && o2 < o1 { o2 } else { o1 };
        sum += ms;
        mx += o2.max(o1);
        mn = mn.min(ms);
    }
    !(mx < acc || sum - mn >= acc)
}
