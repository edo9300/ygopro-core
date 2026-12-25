//! Where cards are: per-player zones and lists.
//!
//! Upstream: `player_info`, `field::add_card`, `field::reset_sequence`,
//! `field::is_location_useable`.

use crate::card::{Card, CardId};
use crate::types::constants as c;
use crate::types::Player;

#[allow(clippy::cast_possible_truncation)]
mod loc {
    use super::c;
    pub const DECK: u8 = c::LOCATION_DECK as u8;
    pub const HAND: u8 = c::LOCATION_HAND as u8;
    pub const MZONE: u8 = c::LOCATION_MZONE as u8;
    pub const SZONE: u8 = c::LOCATION_SZONE as u8;
    pub const GRAVE: u8 = c::LOCATION_GRAVE as u8;
    pub const REMOVED: u8 = c::LOCATION_REMOVED as u8;
    pub const EXTRA: u8 = c::LOCATION_EXTRA as u8;
    pub const ONFIELD: u8 = c::LOCATION_ONFIELD as u8;
}
pub(crate) use loc::{DECK, EXTRA, GRAVE, HAND, MZONE, ONFIELD, REMOVED, SZONE};

/// One player's side of the field. Upstream: `player_info`.
#[derive(Debug, Clone)]
pub(crate) struct PlayerField {
    pub(crate) lp: i32,
    pub(crate) used_location: u32,
    pub(crate) disabled_location: u32,
    pub(crate) extra_p_count: u32,
    pub(crate) mzone: [Option<CardId>; 7],
    pub(crate) szone: [Option<CardId>; 8],
    pub(crate) main: Vec<CardId>,
    pub(crate) hand: Vec<CardId>,
    pub(crate) grave: Vec<CardId>,
    pub(crate) removed: Vec<CardId>,
    pub(crate) extra: Vec<CardId>,
    /// Upstream: `extra_lists_main` / `extra_lists_hand` / `extra_lists_extra` / `extra_extra_p_count` / `tag_index`:
    /// the decks of the other duelists of a tag team.
    pub(crate) extra_lists_main: Vec<Vec<CardId>>,
    pub(crate) extra_lists_hand: Vec<Vec<CardId>>,
    pub(crate) extra_lists_extra: Vec<Vec<CardId>>,
    pub(crate) extra_extra_p_count: Vec<u32>,
    pub(crate) tag_index: usize,
    /// Upstream: `start_lp`, `exchanges`, `recharge` (relay duels).
    pub(crate) start_lp: i32,
    pub(crate) exchanges: usize,
    pub(crate) recharge: bool,
}

impl PlayerField {
    pub(crate) fn new(life_points: u32) -> Self {
        Self {
            lp: i32::try_from(life_points).unwrap_or(i32::MAX),
            used_location: 0,
            disabled_location: 0,
            extra_p_count: 0,
            mzone: [None; 7],
            szone: [None; 8],
            main: Vec::new(),
            hand: Vec::new(),
            grave: Vec::new(),
            removed: Vec::new(),
            extra: Vec::new(),
            extra_lists_main: Vec::new(),
            extra_lists_hand: Vec::new(),
            extra_lists_extra: Vec::new(),
            extra_extra_p_count: Vec::new(),
            tag_index: 0,
            start_lp: i32::try_from(life_points).unwrap_or(i32::MAX),
            exchanges: 0,
            recharge: false,
        }
    }

    /// The list for a location that is a plain list, if it is one.
    pub(crate) fn list(&self, location: u8) -> Option<&Vec<CardId>> {
        match location {
            DECK => Some(&self.main),
            HAND => Some(&self.hand),
            GRAVE => Some(&self.grave),
            REMOVED => Some(&self.removed),
            EXTRA => Some(&self.extra),
            _ => None,
        }
    }
}

/// Both players' fields and the duel-wide rule flags.
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub(crate) players: [PlayerField; 2],
    pub(crate) options: u64,
    /// The id counter shared by cards, effects and chains. Upstream: `infos.field_id`.
    pub(crate) field_id: u32,
    /// Upstream: `infos.turn_id`, copied into `card::turnid` when a card is placed.
    pub(crate) turn_id: u32,
    /// The effects active on the field. Upstream: `field::effects`.
    pub(crate) effects: crate::effects::FieldEffects,
}

fn idx(p: Player) -> usize {
    usize::from(p.id())
}

impl Field {
    /// Upstream: `field::is_flag`: every bit of `flag` is set in the duel options.
    pub(crate) fn is_flag(&self, flag: u64) -> bool {
        self.options & flag == flag
    }

    /// Upstream: `field::has_separate_pzone` (the parameter is unused upstream).
    pub(crate) fn has_separate_pzone(&self, _player: u8) -> bool {
        self.is_flag(c::DUEL_SEPARATE_PZONE)
    }

    /// Upstream: `field::get_pzone_zones_flag`: the Pendulum Zone bits of the zone masks (bits 14 and 15 of each side) that
    /// stay unavailable because the Pendulum Zones are the Spell and Trap Zones 0 and 4.
    pub(crate) fn get_pzone_zones_flag(&self) -> u32 {
        let mut flag = 0;
        if !self.has_separate_pzone(0) {
            flag |= 0xC000u32;
        }
        if !self.has_separate_pzone(1) {
            flag |= 0xC000u32 << 16;
        }
        flag
    }

    /// Upstream: `field::is_field_location_valid` (`Debug.AddCard`): whether `sequence` exists in a field `location`.
    pub(crate) fn is_field_location_valid(&self, mut location: u32, mut sequence: u32) -> bool {
        if u64::from(location) == c::LOCATION_EMZONE {
            sequence += 5;
            location = c::LOCATION_MZONE as u32;
        }
        if u64::from(location) == c::LOCATION_MMZONE {
            location = c::LOCATION_MZONE as u32;
            sequence += u32::from(self.is_flag(c::DUEL_3_COLUMNS_FIELD));
        }
        if u64::from(location) == c::LOCATION_STZONE {
            location = c::LOCATION_SZONE as u32;
            sequence += u32::from(self.is_flag(c::DUEL_3_COLUMNS_FIELD));
        }
        let location = u64::from(location);
        if location & c::LOCATION_ONFIELD == 0 {
            return true;
        }
        if location == c::LOCATION_MZONE {
            sequence < 7
        } else if location == c::LOCATION_SZONE {
            sequence < 8
        } else if location == c::LOCATION_FZONE {
            sequence < 2
        } else if location == c::LOCATION_PZONE {
            sequence < 3
        } else {
            true
        }
    }

    /// Types that go to the Extra Deck. Upstream: `field::get_extra_deck_types`.
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn extra_deck_types(&self) -> u32 {
        let base = c::TYPE_FUSION | c::TYPE_SYNCHRO | c::TYPE_XYZ | c::TYPE_LINK;
        let all = if self.is_flag(c::DUEL_EXTRA_DECK_RITUAL) {
            base | c::TYPE_RITUAL
        } else {
            base
        };
        all as u32
    }

    /// Upstream: `field::get_pzone_index`: the Spell-zone slot of Pendulum Zone `seq` (0 left, 1 right).
    pub(crate) fn pzone_index(&self, seq: u32) -> usize {
        if seq > 1 {
            return 0;
        }
        let seq = seq as usize;
        if self.has_separate_pzone(0) {
            seq + 6
        } else if self.is_flag(c::DUEL_3_COLUMNS_FIELD) {
            seq * 2 + 1
        } else {
            seq * 4
        }
    }

    /// Upstream: `field::is_location_useable(player, LOCATION_PZONE, side)`.
    pub(crate) fn pzone_useable(&self, player: Player, side: u32) -> bool {
        if !self.is_flag(c::DUEL_PZONE) {
            return false;
        }
        let p = &self.players[idx(player)];
        (p.disabled_location | p.used_location) & (0x100 << self.pzone_index(side)) == 0
    }

    /// Upstream: `field::is_location_useable` for a one-byte location.
    pub(crate) fn is_location_useable(&self, player: Player, location: u8, sequence: u32) -> bool {
        self.is_location_useable_wide(player, u32::from(location), sequence)
    }

    /// Upstream: `field::is_location_useable`: the given slot of `LOCATION_MZONE` / `SZONE` (or the symbolic zones) is free.
    pub(crate) fn is_location_useable_wide(
        &self,
        player: Player,
        mut location: u32,
        mut sequence: u32,
    ) -> bool {
        let p = &self.players[idx(player)];
        let flag = p.disabled_location | p.used_location;
        if u64::from(location) == c::LOCATION_EMZONE {
            sequence += 5;
            location = c::LOCATION_MZONE as u32;
        }
        if u64::from(location) == c::LOCATION_MMZONE {
            location = c::LOCATION_MZONE as u32;
            sequence += u32::from(self.is_flag(c::DUEL_3_COLUMNS_FIELD));
        }
        if u64::from(location) == c::LOCATION_STZONE {
            location = c::LOCATION_SZONE as u32;
            sequence += u32::from(self.is_flag(c::DUEL_3_COLUMNS_FIELD));
        }
        match u64::from(location) {
            c::LOCATION_MZONE => {
                if sequence >= 32 || flag & (1 << sequence) != 0 {
                    return false;
                }
                if sequence >= 5 {
                    let o = &self.players[idx(player.opponent())];
                    let oppo = o.disabled_location | o.used_location;
                    if oppo & (1 << (11 - sequence)) != 0 {
                        return false;
                    }
                }
                true
            }
            c::LOCATION_SZONE => sequence < 24 && flag & (0x100 << sequence) == 0,
            c::LOCATION_FZONE => sequence < 19 && flag & (0x100 << (5 + sequence)) == 0,
            c::LOCATION_PZONE => self.pzone_useable(player, sequence),
            _ => true,
        }
    }

    /// Renumbers a list location's cards 0..n. Upstream: `field::reset_sequence`.
    pub(crate) fn reset_sequence(&self, cards: &mut [Card], player: Player, location: u8) {
        if location & ONFIELD != 0 {
            return;
        }
        if let Some(list) = self.players[idx(player)].list(location) {
            for (i, id) in list.iter().enumerate() {
                cards[id.0 as usize].sequence = u32::try_from(i).expect("list fits u32");
            }
        }
    }

    /// Takes a card out of its location, remembering where it was. Upstream: `field::remove_card`.
    pub(crate) fn remove_card(&mut self, cards: &mut [Card], id: CardId) {
        let (Some(player), location, sequence) = (
            {
                let c = &cards[id.0 as usize];
                c.controller
            },
            cards[id.0 as usize].location,
            cards[id.0 as usize].sequence,
        ) else {
            return;
        };
        if location == 0 {
            return;
        }
        cards[id.0 as usize].stat_reported = [crate::card::STAT_UNSEEN; 2];
        let pf = &mut self.players[idx(player)];
        let remove_at = |v: &mut Vec<CardId>| {
            v.remove(sequence as usize);
        };
        match location {
            MZONE => {
                pf.mzone[sequence as usize] = None;
                pf.used_location &= !(1 << sequence);
            }
            SZONE => {
                pf.szone[sequence as usize] = None;
                pf.used_location &= !(0x100 << sequence);
            }
            DECK => {
                remove_at(&mut pf.main);
                self.reset_sequence(cards, player, DECK);
            }
            HAND => {
                remove_at(&mut pf.hand);
                self.reset_sequence(cards, player, HAND);
            }
            GRAVE => {
                remove_at(&mut pf.grave);
                self.reset_sequence(cards, player, GRAVE);
            }
            REMOVED => {
                remove_at(&mut pf.removed);
                self.reset_sequence(cards, player, REMOVED);
            }
            EXTRA => {
                remove_at(&mut pf.extra);
                if cards[id.0 as usize].is_pendulum()
                    && cards[id.0 as usize].position & c::POS_FACEUP as u32 != 0
                {
                    pf.extra_p_count -= 1;
                }
                self.reset_sequence(cards, player, EXTRA);
            }
            _ => {}
        }
        let card = &mut cards[id.0 as usize];
        card.previous = crate::card::Previous {
            controller: card.controller,
            location: card.location,
            sequence: card.sequence,
            position: card.position,
            pzone: card.pzone,
        };
        card.pzone = false;
        card.controller = None;
        card.location = 0;
        card.sequence = 0;
    }

    /// Takes the next id. Upstream: `infos.field_id++`.
    pub(crate) fn next_field_id(&mut self) -> u32 {
        let id = self.field_id;
        self.field_id += 1;
        id
    }

    /// Places `id` for `player` at `location`/`sequence`. Upstream: `field::add_card`.
    ///
    /// Returns `false` (and does nothing) if the card is already placed or the zone is taken.
    pub(crate) fn add_card(
        &mut self,
        cards: &mut [Card],
        player: Player,
        id: CardId,
        mut location: u8,
        sequence: u32,
        pzone: bool,
    ) -> bool {
        if cards[id.0 as usize].location != 0 {
            return false;
        }
        cards[id.0 as usize].stat_reported = [crate::card::STAT_UNSEEN; 2];
        if !self.is_location_useable(player, location, sequence) {
            return false;
        }
        let ed_types = self.extra_deck_types();
        let (extra_monster, fusion, pendulum, faceup_sendto) = {
            let card = &cards[id.0 as usize];
            // `sendto_param.position` is unset (0) for a freshly created card, so it is never faceup.
            (
                card.is_extra_deck_monster(ed_types),
                card.is_fusion(),
                card.is_pendulum(),
                card.sendto.position & c::POS_FACEUP as u32 != 0,
            )
        };
        // Extra deck monsters (and, explicitly, Fusion Spells) start in the Extra Deck;
        // other cards sent to the Extra Deck go to the main deck unless they are faceup Pendulums.
        if extra_monster || fusion {
            if location == DECK || location == HAND {
                location = EXTRA;
                cards[id.0 as usize].sendto.position = c::POS_FACEDOWN_DEFENSE as u32;
            }
        } else if location == EXTRA && !(pendulum && faceup_sendto) {
            location = DECK;
            cards[id.0 as usize].sendto.position = c::POS_FACEDOWN_DEFENSE as u32;
        }
        {
            let card = &mut cards[id.0 as usize];
            card.controller = Some(player);
            card.location = location;
            card.pzone = pzone;
        }
        let pf = &mut self.players[idx(player)];
        match location {
            MZONE => {
                pf.mzone[sequence as usize] = Some(id);
                cards[id.0 as usize].sequence = sequence;
            }
            SZONE => {
                // `list_szone` has 8 slots; a larger sequence is out of range for the C++ too.
                pf.szone[sequence as usize] = Some(id);
                cards[id.0 as usize].sequence = sequence;
            }
            DECK => {
                cards[id.0 as usize].sendto.position = c::POS_FACEDOWN as u32;
                if sequence == 1 {
                    // deck bottom
                    pf.main.insert(0, id);
                    self.reset_sequence(cards, player, DECK);
                } else {
                    // sequence 0: deck top; anything else: top (the C++ also flags a shuffle check)
                    pf.main.push(id);
                    cards[id.0 as usize].sequence = u32::try_from(pf.main.len() - 1).expect("fits");
                }
            }
            HAND => {
                // no `EFFECT_PUBLIC` effect can exist yet
                cards[id.0 as usize].sendto.position = c::POS_FACEDOWN as u32;
                pf.hand.push(id);
                cards[id.0 as usize].sequence = u32::try_from(pf.hand.len() - 1).expect("fits");
            }
            GRAVE => {
                pf.grave.push(id);
                cards[id.0 as usize].sequence = u32::try_from(pf.grave.len() - 1).expect("fits");
            }
            REMOVED => {
                pf.removed.push(id);
                cards[id.0 as usize].sequence = u32::try_from(pf.removed.len() - 1).expect("fits");
            }
            EXTRA => {
                let faceup_pendulum = pendulum && faceup_sendto;
                if pf.extra_p_count == 0 || faceup_pendulum {
                    pf.extra.push(id);
                } else {
                    let at = pf.extra.len() - pf.extra_p_count as usize;
                    pf.extra.insert(at, id);
                }
                if faceup_pendulum {
                    pf.extra_p_count += 1;
                }
                self.reset_sequence(cards, player, EXTRA);
            }
            // Locations without a list: out of the game (`Duel.SendtoDeck` with the
            // sequence -2) and anything `is_location_useable` accepts but no list holds
            // (`LOCATION_OVERLAY`, the field zones, 0). Upstream's `switch (location)`
            // simply has no case for them: the card is placed, joins no list.
            _ => {}
        }
        let pf = &mut self.players[idx(player)];
        if location == MZONE {
            pf.used_location |= 1 << sequence;
        }
        if location == SZONE {
            pf.used_location |= 0x100 << sequence;
        }
        let fieldid = self.next_field_id();
        let card = &mut cards[id.0 as usize];
        card.fieldid = fieldid;
        card.fieldid_r = fieldid;
        card.turnid = self.turn_id;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::CardData;

    fn setup(n: u32) -> (Field, Vec<Card>) {
        let f = Field {
            players: [PlayerField::new(8000), PlayerField::new(8000)],
            options: 0,
            field_id: 1,
            turn_id: 0,
            effects: crate::effects::FieldEffects::default(),
        };
        let cards = (0..n)
            .map(|i| {
                Card::new(
                    CardData {
                        code: 100 + i,
                        card_type: 0x11,
                        ..CardData::default()
                    },
                    Player::One,
                )
            })
            .collect();
        (f, cards)
    }

    #[test]
    fn deck_sequence_one_inserts_at_the_bottom_and_renumbers() {
        let (mut f, mut cards) = setup(4);
        for (i, seq) in [0u32, 1, 2, 3].into_iter().enumerate() {
            assert!(f.add_card(&mut cards, Player::One, CardId(i as u32), DECK, seq, false));
        }
        // 0 pushed; 1 inserted in front; 2 and 3 pushed => [1, 0, 2, 3]
        let order: Vec<u32> = f.players[0].main.iter().map(|id| id.0).collect();
        assert_eq!(order, [1, 0, 2, 3]);
        let seqs: Vec<u32> = (0..4).map(|i| cards[i].sequence).collect();
        assert_eq!(seqs, [1, 0, 2, 3]);
    }

    #[test]
    fn a_placed_card_or_a_taken_zone_is_refused() {
        let (mut f, mut cards) = setup(3);
        assert!(f.add_card(&mut cards, Player::One, CardId(0), MZONE, 2, false));
        assert!(
            !f.add_card(&mut cards, Player::One, CardId(1), MZONE, 2, false),
            "zone taken"
        );
        assert!(
            !f.add_card(&mut cards, Player::One, CardId(0), DECK, 0, false),
            "already placed"
        );
        assert!(
            f.add_card(&mut cards, Player::One, CardId(2), SZONE, 2, false),
            "different zone type"
        );
    }

    #[test]
    fn extra_deck_monsters_are_redirected_to_the_extra_deck() {
        let (mut f, mut cards) = setup(2);
        cards[0].data.card_type = c::TYPE_MONSTER as u32 | c::TYPE_FUSION as u32;
        assert!(f.add_card(&mut cards, Player::One, CardId(0), DECK, 0, false));
        assert_eq!(cards[0].location, EXTRA);
        // a plain monster placed in the Extra Deck goes to the main deck instead
        assert!(f.add_card(&mut cards, Player::One, CardId(1), EXTRA, 0, false));
        assert_eq!(cards[1].location, DECK);
    }

    #[test]
    fn extra_monster_zones_conflict_with_the_opponents_linked_slot() {
        let (mut f, mut cards) = setup(2);
        assert!(f.add_card(&mut cards, Player::One, CardId(0), MZONE, 5, false));
        // player two's zone 6 faces player one's zone 5 (11 - 6)
        assert!(!f.is_location_useable(Player::Two, MZONE, 6));
        assert!(f.is_location_useable(Player::Two, MZONE, 5));
    }
}
