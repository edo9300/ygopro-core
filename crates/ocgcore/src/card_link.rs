//! Link-marker and column geometry: `card::get_linked_zone`, `get_column_zone`, the linked and
//! mutually linked card sets and the (extra) link states.
//!
//! Upstream: the matching `card::` and `field::get_linked_zone` functions. Zone masks use
//! upstream's layout: bits 0-7 the controller's monster zones, 8-15 their spell/trap zones and
//! 16-31 the same for the opponent.

use crate::api::Duel;
use crate::field::{MZONE, ONFIELD, SZONE};
use crate::ids::CardId;
use crate::types::constants as c;

fn has(marker: u32, dir: u64) -> bool {
    u64::from(marker) & dir != 0
}

/// Swaps the controller and opponent halves of a zone mask.
pub(crate) fn swap_halves(zone: u32) -> u32 {
    ((zone & 0xffff) << 16) | (zone >> 16)
}

impl Duel {
    fn controller_index(&self, card: CardId) -> usize {
        self.cards[card.0 as usize]
            .controller
            .map_or(0, |p| usize::from(p.id()))
    }

    /// Upstream: `field::get_cards_in_zone`.
    pub(crate) fn cards_in_zone(&self, zone: u32, player: usize, location: u8) -> Vec<CardId> {
        let mut out = Vec::new();
        if location & ONFIELD == 0 {
            return out;
        }
        if location & MZONE != 0 {
            for (i, c) in self.field.players[player].mzone.iter().enumerate() {
                if zone & (1 << i) != 0 {
                    out.extend(*c);
                }
            }
        }
        if location & SZONE != 0 {
            for (i, c) in self.field.players[player].szone.iter().enumerate() {
                if zone & (0x100 << i) != 0 {
                    out.extend(*c);
                }
            }
        }
        out
    }

    /// Upstream: `field::get_linked_cards`: the cards in the zones `player` points to (in `location1`) and in the zones the
    /// other player's Link Monsters point to (in `location2`).
    pub(crate) fn field_get_linked_cards(
        &mut self,
        player: u8,
        location1: u8,
        location2: u8,
    ) -> Vec<CardId> {
        let p = usize::from(player);
        let z0 = self.field_linked_zone(p, false, false);
        let z1 = self.field_linked_zone(1 - p, false, false);
        let mut out = self.cards_in_zone(z0, p, location1);
        out.extend(self.cards_in_zone(z1, 1 - p, location2));
        out
    }

    /// Upstream: `card::get_column_zone`.
    pub(crate) fn card_column_zone(&self, card: CardId, loc1: u32, left: i32, right: i32) -> u32 {
        let k = &self.cards[card.0 as usize];
        let (loc2, cur_seq) = (u32::from(k.location), k.sequence as i32);
        let onfield = u32::from(ONFIELD);
        if loc1 & onfield == 0 || loc2 & onfield == 0 || left < 0 || right < 0 {
            return 0;
        }
        let mut seq = cur_seq;
        if loc2 & u32::from(SZONE) != 0 && seq >= 5 {
            return 0;
        }
        if loc2 & u32::from(MZONE) != 0 && (seq == 5 || seq == 6) {
            seq = if seq == 5 { 1 } else { 3 };
        }
        let seq1 = (seq - left).max(0);
        let seq2 = (seq + right).min(4);
        let mzone = loc2 == u32::from(MZONE);
        let chkextra = |s: i32| !mzone || cur_seq < 5 || cur_seq != s;
        let emz = self.field.is_flag(c::DUEL_EMZONE);
        let mut zones: u32 = 0;
        if loc1 & u32::from(MZONE) != 0 {
            for s in seq1..=seq2 {
                zones |= (1 << s) | (1 << (16 + (4 - s)));
                if emz {
                    if s == 1 && chkextra(5) {
                        zones |= (1 << 5) | (1 << (16 + 6));
                    } else if s == 3 && chkextra(6) {
                        zones |= (1 << 6) | (1 << (16 + 5));
                    }
                }
            }
        }
        if loc1 & u32::from(SZONE) != 0 {
            for s in seq1..=seq2 {
                zones |= (1 << (8 + s)) | (1 << (16 + 8 + (4 - s)));
            }
        }
        let shift = if loc2 == u32::from(SZONE) { 8 } else { 0 };
        zones & !((1u32 << cur_seq) << shift)
    }

    /// Upstream: `card::get_column_cards`.
    pub(crate) fn card_column_cards(&self, card: CardId, left: i32, right: i32) -> Vec<CardId> {
        let k = &self.cards[card.0 as usize];
        if k.location & ONFIELD == 0 {
            return Vec::new();
        }
        let p = self.controller_index(card);
        let zone = self.card_column_zone(card, u32::from(ONFIELD), left, right);
        let mut out = self.cards_in_zone(zone, p, ONFIELD);
        out.extend(self.cards_in_zone(zone >> 16, 1 - p, ONFIELD));
        out
    }

    /// Upstream: `card::is_all_column`.
    pub(crate) fn card_is_all_column(&self, card: CardId) -> bool {
        let k = &self.cards[card.0 as usize];
        if k.location & ONFIELD == 0 {
            return false;
        }
        let mut full = 3;
        if self.field.is_flag(c::DUEL_EMZONE) && (k.sequence == 1 || k.sequence == 3) {
            full += 1;
        }
        self.card_column_cards(card, 0, 0).len() == full
    }

    /// Upstream: `card::get_linked_zone`.
    pub(crate) fn card_linked_zone(&mut self, card: CardId, free: bool) -> u32 {
        let ty = u64::from(self.card_get_type(card));
        let k = &self.cards[card.0 as usize];
        if ty & c::TYPE_LINK == 0
            || k.location & ONFIELD == 0
            || u64::from(k.status) & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP) != 0
        {
            return 0;
        }
        let (s, location) = (k.sequence as i32, k.location);
        let marker = self.card_get_link_marker(card);
        let k = &self.cards[card.0 as usize];
        let emz = self.field.is_flag(c::DUEL_EMZONE);
        let m = |dir: u64| has(marker, dir);
        let mut zones: u32 = 0;
        if location == MZONE {
            if s > 0 && s <= 4 && m(c::LINK_MARKER_LEFT) {
                zones |= 1 << (s - 1);
            }
            if s <= 3 && m(c::LINK_MARKER_RIGHT) {
                zones |= 1 << (s + 1);
            }
            if s < 5 {
                if s > 0 && m(c::LINK_MARKER_BOTTOM_LEFT) {
                    zones |= 1 << (s + 7);
                }
                if s < 4 && m(c::LINK_MARKER_BOTTOM_RIGHT) {
                    zones |= 1 << (s + 9);
                }
                if m(c::LINK_MARKER_BOTTOM) {
                    zones |= 1 << (s + 8);
                }
            }
            if emz {
                if (s == 0 && m(c::LINK_MARKER_TOP_RIGHT))
                    || (s == 1 && m(c::LINK_MARKER_TOP))
                    || (s == 2 && m(c::LINK_MARKER_TOP_LEFT))
                {
                    zones |= (1 << 5) | (1 << (16 + 6));
                }
                if (s == 2 && m(c::LINK_MARKER_TOP_RIGHT))
                    || (s == 3 && m(c::LINK_MARKER_TOP))
                    || (s == 4 && m(c::LINK_MARKER_TOP_LEFT))
                {
                    zones |= (1 << 6) | (1 << (16 + 5));
                }
                if s == 5 {
                    if m(c::LINK_MARKER_BOTTOM_LEFT) {
                        zones |= 1;
                    }
                    if m(c::LINK_MARKER_BOTTOM) {
                        zones |= 1 << 1;
                    }
                    if m(c::LINK_MARKER_BOTTOM_RIGHT) {
                        zones |= 1 << 2;
                    }
                    if m(c::LINK_MARKER_TOP_LEFT) {
                        zones |= 1 << (16 + 4);
                    }
                    if m(c::LINK_MARKER_TOP) {
                        zones |= 1 << (16 + 3);
                    }
                    if m(c::LINK_MARKER_TOP_RIGHT) {
                        zones |= 1 << (16 + 2);
                    }
                }
                if s == 6 {
                    if m(c::LINK_MARKER_BOTTOM_LEFT) {
                        zones |= 1 << 2;
                    }
                    if m(c::LINK_MARKER_BOTTOM) {
                        zones |= 1 << 3;
                    }
                    if m(c::LINK_MARKER_BOTTOM_RIGHT) {
                        zones |= 1 << 4;
                    }
                    if m(c::LINK_MARKER_TOP_LEFT) {
                        zones |= 1 << (16 + 2);
                    }
                    if m(c::LINK_MARKER_TOP) {
                        zones |= 1 << (16 + 1);
                    }
                    if m(c::LINK_MARKER_TOP_RIGHT) {
                        zones |= 1 << 16;
                    }
                }
            }
        } else if location == SZONE {
            if s > 4 {
                return 0;
            }
            if s > 0 {
                if m(c::LINK_MARKER_LEFT) {
                    zones |= 1 << (s + 7);
                }
                if m(c::LINK_MARKER_TOP_LEFT) {
                    zones |= 1 << (s - 1);
                }
            }
            if s < 4 {
                if m(c::LINK_MARKER_RIGHT) {
                    zones |= 1 << (s + 9);
                }
                if m(c::LINK_MARKER_TOP_RIGHT) {
                    zones |= 1 << (s + 1);
                }
            }
            if m(c::LINK_MARKER_TOP) {
                zones |= 1 << s;
            }
        }
        if free {
            let me = k.controller.unwrap_or(crate::types::Player::One);
            let opp = me.opponent();
            for i in 0..8u32 {
                if !self.field.is_location_useable(me, MZONE, i) {
                    zones &= !(1 << i);
                }
                if !self.field.is_location_useable(me, SZONE, i) {
                    zones &= !(1 << (i + 8));
                }
                if !self.field.is_location_useable(opp, MZONE, i) {
                    zones &= !(1 << (i + 16));
                }
                if !self.field.is_location_useable(opp, SZONE, i) {
                    zones &= !(1 << (i + 24));
                }
            }
        }
        zones
    }

    /// Upstream: `card::get_linked_cards` for `zones == 0`.
    pub(crate) fn card_linked_cards(&mut self, card: CardId, zones: u32) -> Vec<CardId> {
        let k = &self.cards[card.0 as usize];
        if u64::from(k.data.card_type) & c::TYPE_LINK == 0
            || k.location & ONFIELD == 0
            || u64::from(k.status) & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP) != 0
        {
            return Vec::new();
        }
        let p = self.controller_index(card);
        let linked = if zones != 0 {
            zones
        } else {
            self.card_linked_zone(card, false)
        };
        let mut out = self.cards_in_zone(linked, p, ONFIELD);
        out.extend(self.cards_in_zone(linked >> 16, 1 - p, ONFIELD));
        out.retain(|&id| {
            let k = &self.cards[id.0 as usize];
            !(k.location == SZONE && u64::from(k.data.card_type) & c::TYPE_LINK == 0)
        });
        out
    }

    /// Upstream: `card::is_mutual_linked`.
    fn card_is_mutual_linked(
        &mut self,
        card: CardId,
        other: CardId,
        mut zones1: u32,
        zones2: u32,
    ) -> bool {
        if zones1 == 0 {
            zones1 = self.card_linked_zone(card, false);
        }
        let (o_loc, o_seq, o_ctrl) = {
            let o = &self.cards[other.0 as usize];
            (o.location, o.sequence, o.controller)
        };
        let (c_loc, c_seq, c_ctrl) = {
            let k = &self.cards[card.0 as usize];
            (k.location, k.sequence, k.controller)
        };
        let szone = |l: u8| if l == SZONE { 8 } else { 0 };
        let player = if c_ctrl == o_ctrl { 0 } else { 16 };
        if zones1 & (1u32 << (o_seq + szone(o_loc) + player)) != 0 {
            let z2 = if zones2 != 0 {
                zones2
            } else {
                self.card_linked_zone(other, false)
            };
            return z2 & (1u32 << (c_seq + szone(c_loc) + player)) != 0;
        }
        false
    }

    /// Upstream: `card::get_mutual_linked_zone`.
    pub(crate) fn card_mutual_linked_zone(&mut self, card: CardId) -> u32 {
        let linked = self.card_linked_zone(card, false);
        if linked == 0 {
            return 0;
        }
        let mut zones = 0;
        for other in self.card_linked_cards(card, linked) {
            let zone = self.card_linked_zone(other, false);
            if self.card_is_mutual_linked(card, other, linked, zone) {
                let o = &self.cards[other.0 as usize];
                let szone = if o.location == SZONE { 8 } else { 0 };
                let player = if self.cards[card.0 as usize].controller == o.controller {
                    0
                } else {
                    16
                };
                zones |= 1u32 << (o.sequence + szone + player);
            }
        }
        zones
    }

    /// Upstream: `card::get_mutual_linked_cards`.
    pub(crate) fn card_mutual_linked_cards(&mut self, card: CardId) -> Vec<CardId> {
        let k = &self.cards[card.0 as usize];
        if u64::from(k.data.card_type) & c::TYPE_LINK == 0 || k.location & ONFIELD == 0 {
            return Vec::new();
        }
        let p = self.controller_index(card);
        let zone = self.card_mutual_linked_zone(card);
        let mut out = self.cards_in_zone(zone, p, ONFIELD);
        out.extend(self.cards_in_zone(zone >> 16, 1 - p, ONFIELD));
        out
    }

    /// Upstream: `field::get_linked_zone`.
    pub(crate) fn field_linked_zone(
        &mut self,
        player: usize,
        free: bool,
        actually_linked: bool,
    ) -> u32 {
        let mut zones = 0;
        let mut own: Vec<CardId> = self.field.players[player]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        own.extend(self.field.players[player].szone.iter().flatten().copied());
        for id in own {
            zones |= self.card_linked_zone(id, free);
        }
        let mut opp_zones = 0;
        let mut opp: Vec<CardId> = self.field.players[1 - player]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        opp.extend(
            self.field.players[1 - player]
                .szone
                .iter()
                .flatten()
                .copied(),
        );
        for id in opp {
            opp_zones |= self.card_linked_zone(id, free);
        }
        zones |= swap_halves(opp_zones);
        if !actually_linked {
            for e in self.filter_field_effect(c::EFFECT_BECOME_LINKED_ZONE) {
                let value = self.effect_get_value(e, None, &[]) as u32;
                if value != 0 {
                    zones |= (value >> (16 * player)) & 0x7f;
                }
            }
        }
        zones
    }

    /// Upstream: `card::is_link_state`.
    pub(crate) fn card_is_link_state(&mut self, card: CardId) -> bool {
        if self.cards[card.0 as usize].location & ONFIELD == 0 {
            return false;
        }
        if !self.card_linked_cards(card, 0).is_empty() {
            return true;
        }
        let p = self.controller_index(card);
        let k = &self.cards[card.0 as usize];
        let szone = if k.location == SZONE { 8 } else { 0 };
        let seq = k.sequence;
        (self.field_linked_zone(p, false, true) >> (seq + szone)) & 1 != 0
    }

    /// Upstream: `card::is_extra_link_state`.
    pub(crate) fn card_is_extra_link_state(&mut self, card: CardId) -> bool {
        let k = &self.cards[card.0 as usize];
        if k.location != MZONE {
            return false;
        }
        let mut checked: u32 = 1 << k.sequence;
        let p = self.controller_index(card);
        let mut linked = self.card_mutual_linked_zone(card);
        loop {
            if ((linked >> 5) | (linked >> (16 + 6))) & ((linked >> 6) | (linked >> (16 + 5))) & 1
                != 0
            {
                return true;
            }
            let checking = linked & !checked;
            if checking == 0 {
                return false;
            }
            let rightmost = checking & checking.wrapping_neg();
            checked |= rightmost;
            if rightmost < 0x10000 {
                let idx = rightmost.trailing_zeros() as usize;
                let id = if idx < 8 {
                    self.field.players[p].mzone.get(idx).copied().flatten()
                } else {
                    self.field.players[p].szone.get(idx - 8).copied().flatten()
                };
                if let Some(id) = id {
                    linked |= self.card_mutual_linked_zone(id);
                }
            } else {
                let idx = (rightmost >> 16).trailing_zeros() as usize;
                let id = if idx < 8 {
                    self.field.players[1 - p].mzone.get(idx).copied().flatten()
                } else {
                    self.field.players[1 - p]
                        .szone
                        .get(idx - 8)
                        .copied()
                        .flatten()
                };
                if let Some(id) = id {
                    linked |= swap_halves(self.card_mutual_linked_zone(id));
                }
            }
        }
    }
}
