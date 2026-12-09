//! Choosing cards and sending them to the Graveyard.
//!
//! Upstream: `Processors::SelectCard`, `Processors::SendTo` (rule moves to the Graveyard only,
//! no effects), `field::send_to`, `field::parse_response_cards`.

use super::{emit, timing, Flow, Unit};
use crate::api::{Duel, Host};
use crate::card::CardId;
use crate::field::{GRAVE, MZONE};
use crate::types::constants as c;
use crate::types::Player;

/// Where `send_to` is taking a card. Upstream: `card::sendto_param`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SendToParam {
    pub(crate) player: Option<Player>,
    pub(crate) position: u32,
    pub(crate) location: u8,
    pub(crate) sequence: u32,
}

/// Upstream: `field::return_cards`.
#[derive(Debug, Default)]
pub(crate) struct ReturnCards {
    pub(crate) list: Vec<CardId>,
    pub(crate) canceled: bool,
}

impl<H: Host> Duel<H> {
    /// Upstream: `card::card_operation_sort`, for cards that are not overlay materials.
    pub(super) fn card_operation_less(&self, a: CardId, b: CardId) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let (ca, cb) = (&self.cards[a.0 as usize], &self.cards[b.0 as usize]);
        let (pa, pb) = (ca.controller.map_or(2, Player::id), cb.controller.map_or(2, Player::id));
        if pa != pb {
            let first_is_lower = if pa == 2 || pb == 2 || self.infos.turn_player == Player::One { pa < pb } else { pa > pb };
            return if first_is_lower { Ordering::Less } else { Ordering::Greater };
        }
        if ca.location != cb.location {
            return ca.location.cmp(&cb.location);
        }
        if ca.location & (c::LOCATION_DECK | c::LOCATION_EXTRA | c::LOCATION_GRAVE | c::LOCATION_REMOVED) as u8 != 0 {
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
            for i in 0..self.core.select_cards.len() {
                let bit = i + 32;
                if self.returns.get(bit / 8).is_some_and(|b| b >> (bit % 8) & 1 != 0) {
                    list.push(self.core.select_cards[i]);
                }
            }
        } else {
            let size = u32::from_le_bytes([self.returns_byte(4), self.returns_byte(5), self.returns_byte(6), self.returns_byte(7)]);
            for i in 0..size as usize {
                let idx = match ty {
                    0 => u32::from_le_bytes([0, 1, 2, 3].map(|k| self.returns_byte(8 + i * 4 + k))) as usize,
                    1 => usize::from(u16::from_le_bytes([self.returns_byte(8 + i * 2), self.returns_byte(9 + i * 2)])),
                    _ => usize::from(self.returns_byte(8 + i)),
                };
                if idx >= self.core.select_cards.len() {
                    return false;
                }
                list.push(self.core.select_cards[idx]);
            }
        }
        list.sort_unstable();
        let before = list.len();
        list.dedup();
        let unique = before == list.len();
        self.return_cards.list = list;
        unique
    }

    /// Upstream: `field::process(Processors::SelectCard&)`.
    pub(super) fn select_card(&mut self, player: Player, cancelable: bool, min: &mut u8, max: &mut u8, step: u16) -> Flow {
        if step == 0 {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if *max == 0 || self.core.select_cards.is_empty() {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(player.id()).u64(0);
                });
                return Flow::Done;
            }
            *max = (*max).min(u8::try_from(self.core.select_cards.len()).unwrap_or(u8::MAX));
            *min = (*min).min(*max);
            assert!(!(player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI)), "the simple AI is not ported yet");
            let mut cards = std::mem::take(&mut self.core.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let (mn, mx) = (u32::from(*min), u32::from(*max));
            let infos = &self.cards;
            emit(&mut self.out, |w| {
                w.u8(c::MSG_SELECT_CARD as u8).u8(player.id()).u8(u8::from(cancelable || mn == 0)).u32(mn).u32(mx).u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code);
                    card.write_info_location(w);
                }
            });
            self.core.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit(&mut this.out, |w| {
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

    /// Upstream: `field::send_to(card_set, ..., LOCATION_GRAVE, ...)` for rule moves.
    pub(crate) fn send_to_grave(&mut self, mut targets: Vec<CardId>, reason: u32, reason_player: Option<Player>, playerid: Option<Player>) {
        targets.sort_unstable();
        for &id in &targets {
            let card = &mut self.cards[id.0 as usize];
            card.reason = reason;
            card.reason_player = reason_player;
            let owner = playerid.unwrap_or(card.owner);
            card.sendto = SendToParam { player: Some(owner), position: c::POS_FACEUP as u32, location: GRAVE, sequence: 0 };
        }
        self.proc.emplace(Unit::SendTo { targets, reason, cv: Vec::new(), cvit: 0 });
    }

    /// Upstream: `field::process(Processors::SendTo&)`, effect-free, destination Graveyard.
    pub(super) fn send_to_unit(&mut self, targets: &[CardId], reason: u32, cv: &mut Vec<CardId>, cvit: &mut usize, step: u16) -> Flow {
        match step {
            0 => {
                assert!(
                    reason & (c::REASON_RULE | c::REASON_SUMMON | c::REASON_MATERIAL | c::REASON_BATTLE) as u32 != 0,
                    "effect sends need the effect checks, not ported yet"
                );
                Flow::Next
            }
            4 => {
                *cv = targets.to_vec();
                if cv.len() > 1 {
                    cv.sort_by(|&a, &b| self.card_operation_less(a, b));
                }
                *cvit = 0;
                Flow::Next
            }
            3 => {
                for &id in targets {
                    self.card_enable_field_effect(id, false);
                }
                Flow::Next
            }
            5 => {
                if *cvit == cv.len() {
                    return Flow::Jump(8);
                }
                let id = cv[*cvit];
                self.card_enable_field_effect(id, false);
                let card = &self.cards[id.0 as usize];
                if u64::from(card.data.card_type) & c::TYPE_TOKEN != 0 {
                    // a token leaves the game: moved to a zeroed location
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(card.data.code);
                        card.write_info_location(w);
                        w.u8(0).u8(0).u32(0).u32(0).u32(card.reason);
                    });
                    let fieldid = self.field.next_field_id();
                    let card = &mut self.cards[id.0 as usize];
                    card.fieldid = fieldid;
                    card.fieldid_r = fieldid;
                    self.unplace_card(id);
                    self.cards[id.0 as usize].status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                    *cvit += 1;
                    return Flow::Jump(4);
                }
                self.set_returns_i32(0);
                Flow::Next
            }
            6 => {
                let id = cv[*cvit];
                let card = &self.cards[id.0 as usize];
                let (dest, owner) = (card.sendto.location, card.sendto.player.expect("set by send_to"));
                assert!(dest == GRAVE, "only the Graveyard is ported");
                let control = card.controller.unwrap_or(card.owner);
                self.core.hint_timing[usize::from(control.id())] |= timing::TOGRAVE;
                if card.controller != Some(owner) || card.location != dest {
                    let before = card.clone();
                    let seq = card.sendto.sequence;
                    let moved = self.move_card_public(owner, id, dest, seq);
                    debug_assert!(moved);
                    let position = self.cards[id.0 as usize].sendto.position;
                    self.cards[id.0 as usize].position = position;
                    let card = &self.cards[id.0 as usize];
                    emit(&mut self.out, |w| {
                        w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                        before.write_info_location(w);
                        card.write_info_location(w);
                        w.u32(card.reason);
                    });
                }
                self.cards[id.0 as usize].status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                *cvit += 1;
                Flow::Jump(4)
            }
            9 => {
                for &id in targets {
                    if u64::from(self.cards[id.0 as usize].data.card_type) & c::TYPE_TOKEN == 0 {
                        self.card_enable_field_effect(id, true);
                    }
                }
                Flow::Next
            }
            11 => {
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
            _ => Flow::Next, // replacement, events and resets only matter with effects
        }
    }

    /// Upstream: `field::release(card_set, nullptr, reason, reason_player)`.
    pub(super) fn release(&mut self, mut targets: Vec<CardId>, reason: u32, reason_player: Player) {
        targets.sort_unstable();
        for &id in &targets {
            let card = &mut self.cards[id.0 as usize];
            card.reason = reason;
            card.reason_player = Some(reason_player);
            card.sendto = SendToParam { player: Some(card.owner), position: c::POS_FACEUP as u32, location: GRAVE, sequence: 0 };
        }
        self.proc.emplace(Unit::Release { targets, reason, reason_player });
    }

    /// Upstream: `field::process(Processors::Release&)`, effect-free.
    pub(super) fn release_unit(&mut self, targets: &[CardId], reason: u32, reason_player: Player, step: u16) -> Flow {
        let _ = reason_player;
        match step {
            2 => {
                for &id in targets {
                    self.cards[id.0 as usize].reason |= c::REASON_RELEASE as u32;
                }
                Flow::Next
            }
            3 => {
                let reason = reason | c::REASON_RELEASE as u32;
                self.proc.emplace(Unit::SendTo { targets: targets.to_vec(), reason, cv: Vec::new(), cvit: 0 });
                Flow::Next
            }
            4 => {
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
            _ => Flow::Next,
        }
    }

    /// Upstream: `field::process(Processors::SelectTribute&)` with only the summoner's own
    /// monsters as tributes (`core.release_cards`) and a free zone for the Summon.
    pub(super) fn select_tribute(&mut self, player: Player, cancelable: bool, min: u8, max: u8, zone: u32, step: u16) -> Flow {
        assert!(step == 0, "tribute selection with a full field needs SelectUnselectCard, not ported yet");
        let zone = zone & 0x1f;
        assert!(self.useable_count(player, MZONE, zone).count > 0, "tribute selection with a full field needs SelectUnselectCard, not ported yet");
        emit(&mut self.out, |w| {
            w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(player.id()).u64(500);
        });
        self.core.select_cards = self.field.players[usize::from(player.id())].mzone.iter().flatten().copied().collect();
        self.proc.emplace(Unit::SelectTributeP { player, cancelable, min, max });
        Flow::Done
    }

    /// Upstream: `field::process(Processors::SelectTributeP&)`; every tribute counts once.
    pub(super) fn select_tribute_p(&mut self, player: Player, cancelable: bool, min: &mut u8, max: &mut u8, step: u16) -> Flow {
        if step == 0 {
            self.return_cards = ReturnCards::default();
            self.returns.clear();
            if *max == 0 || self.core.select_cards.is_empty() {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(player.id()).u64(0);
                });
                return Flow::Done;
            }
            let total = u8::try_from(self.core.select_cards.len()).unwrap_or(u8::MAX);
            *max = (*max).min(5).min(total);
            *min = (*min).min(*max);
            let mut cards = std::mem::take(&mut self.core.select_cards);
            cards.sort_by(|&a, &b| self.card_operation_less(a, b));
            let (mn, mx) = (u32::from(*min), u32::from(*max));
            let infos = &self.cards;
            emit(&mut self.out, |w| {
                w.u8(c::MSG_SELECT_TRIBUTE as u8).u8(player.id()).u8(u8::from(cancelable || mn == 0)).u32(mn).u32(mx).u32(cards.len() as u32);
                for id in &cards {
                    let card = &infos[id.0 as usize];
                    w.u32(card.data.code).u8(card.controller.map_or(2, |p| p.id())).u8(card.location).u32(card.sequence).u8(1);
                }
            });
            self.core.select_cards = cards;
            return Flow::Next;
        }
        let retry = |this: &mut Self| {
            this.return_cards = ReturnCards::default();
            emit(&mut this.out, |w| {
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
        if n > usize::from(*max) || n < usize::from(*min) {
            return retry(self);
        }
        Flow::Done
    }
}
