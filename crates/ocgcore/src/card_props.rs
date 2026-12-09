//! Card properties as the scripts see them: the printed value changed by the continuous effects
//! registered on the card. Upstream: `card::get_code`, `card::get_type` and friends.

use crate::api::{Duel, Host};
use crate::ids::{CardId, EffectId};
use crate::types::constants as c;

const PLAYER_NONE: i64 = 2;
const MARINE_DOLPHIN: u32 = 78_734_254;
const TWINKLE_MOSS: u32 = 13_857_930;

/// Upstream: `card::second_code`: the second name of the double-name cards.
fn second_code(code: u32) -> u32 {
    match code {
        MARINE_DOLPHIN => 17_955_766,
        TWINKLE_MOSS => 17_732_278,
        _ => 0,
    }
}

impl<H: Host> Duel<H> {
    fn last_plain_add_code(&mut self, card: CardId) -> Option<EffectId> {
        let effects = self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_CODE).unwrap(), false);
        effects.into_iter().rev().find(|&e| self.effects[e.0 as usize].operation == 0)
    }

    /// Upstream: `card::get_code`: the current card name.
    pub(crate) fn card_get_code(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        if self.cards[i].temp_code != u32::MAX {
            return self.cards[i].temp_code;
        }
        let base = self.cards[i].data.code;
        let mut code = base;
        self.cards[i].temp_code = base;
        let changes = self.card_filter_effect(card, u32::try_from(c::EFFECT_CHANGE_CODE).unwrap(), true);
        if let Some(&last) = changes.last() {
            code = u32::try_from(self.effect_get_value(last, Some(card), &[])).unwrap_or(0);
        }
        self.cards[i].temp_code = u32::MAX;
        if code == base {
            let alias = self.cards[i].data.alias;
            if alias != 0 && self.last_plain_add_code(card).is_none() {
                code = alias;
            }
        } else if let Some(data) = self.host_mut().card_data(code) {
            if data.alias != 0 && second_code(code) == 0 {
                code = data.alias;
            }
        }
        code
    }

    /// Upstream: `card::get_another_code`: the current second card name.
    pub(crate) fn card_get_another_code(&mut self, card: CardId) -> u32 {
        let code = self.card_get_code(card);
        if code != self.cards[card.0 as usize].data.code {
            return second_code(code);
        }
        let Some(add) = self.last_plain_add_code(card) else {
            return 0;
        };
        let other = u32::try_from(self.effect_get_value(add, Some(card), &[])).unwrap_or(0);
        if code != other { other } else { 0 }
    }

    /// Upstream: `card::get_type` without the summon-context arguments.
    pub(crate) fn card_get_type(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        let c_ = &self.cards[i];
        let where_ = u64::from(c_.location);
        if where_ & (c::LOCATION_ONFIELD | c::LOCATION_HAND | c::LOCATION_GRAVE) == 0 {
            return c_.data.card_type;
        }
        if c_.temp_type != u32::MAX {
            return c_.temp_type;
        }
        let mut kind = c_.data.card_type;
        self.cards[i].temp_type = kind;
        let mut effects = self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_TYPE).unwrap(), false);
        effects.extend(self.card_filter_effect(card, u32::try_from(c::EFFECT_REMOVE_TYPE).unwrap(), false));
        effects.extend(self.card_filter_effect(card, u32::try_from(c::EFFECT_CHANGE_TYPE).unwrap(), true));
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            // with no summon type, effects that carry an operation (summon-conditional) are skipped
            if operation != 0 {
                continue;
            }
            let value = u32::try_from(self.effect_get_value(e, Some(card), &[PLAYER_NONE]) & 0xffff_ffff).unwrap_or(0);
            if code == c::EFFECT_ADD_TYPE {
                kind |= value;
            } else if code == c::EFFECT_REMOVE_TYPE {
                kind &= !value;
            } else {
                kind = value;
            }
            self.cards[i].temp_type = kind;
        }
        self.cards[i].temp_type = u32::MAX;
        kind
    }

    fn affected(&mut self, card: CardId, code: u64) -> bool {
        self.card_is_affected_by_effect(card, u32::try_from(code).unwrap()).is_some()
    }

    fn is_monster_now(&mut self, card: CardId) -> bool {
        self.cards[card.0 as usize].data.card_type & c::TYPE_MONSTER as u32 != 0
            || self.card_get_type(card) & c::TYPE_MONSTER as u32 != 0
            || self.affected(card, c::EFFECT_PRE_MONSTER)
    }

    /// The add / remove / change pattern shared by attribute and race (no summon context).
    fn bitfield_property(&mut self, card: CardId, base: u64, codes: [u64; 3], temp: fn(&mut crate::card::Card) -> &mut u64) -> u64 {
        let i = card.0 as usize;
        *temp(&mut self.cards[i]) = base;
        let mut effects = self.card_filter_effect(card, u32::try_from(codes[0]).unwrap(), false);
        effects.extend(self.card_filter_effect(card, u32::try_from(codes[1]).unwrap(), false));
        effects.extend(self.card_filter_effect(card, u32::try_from(codes[2]).unwrap(), true));
        let mut value = base;
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation != 0 {
                continue;
            }
            let v = self.effect_get_value(e, Some(card), &[PLAYER_NONE]).cast_unsigned();
            if code == codes[0] {
                value |= v;
            } else if code == codes[1] {
                value &= !v;
            } else if code == codes[2] {
                value = v;
            }
            *temp(&mut self.cards[i]) = value;
        }
        *temp(&mut self.cards[i]) = u64::MAX;
        value
    }

    /// Upstream: `card::get_attribute` without the summon-context arguments.
    pub(crate) fn card_get_attribute(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        if !self.is_monster_now(card) {
            return 0;
        }
        if self.cards[i].temp_attribute != u64::MAX {
            return self.cards[i].temp_attribute as u32;
        }
        let base = u64::from(self.cards[i].data.attribute);
        let codes = [c::EFFECT_ADD_ATTRIBUTE, c::EFFECT_REMOVE_ATTRIBUTE, c::EFFECT_CHANGE_ATTRIBUTE];
        self.bitfield_property(card, base, codes, |k| &mut k.temp_attribute) as u32
    }

    /// Upstream: `card::get_race` without the summon-context arguments.
    pub(crate) fn card_get_race(&mut self, card: CardId) -> u64 {
        let i = card.0 as usize;
        if !self.is_monster_now(card) {
            return 0;
        }
        if self.cards[i].temp_race != u64::MAX {
            return self.cards[i].temp_race;
        }
        let base = self.cards[i].data.race;
        self.bitfield_property(card, base, [c::EFFECT_ADD_RACE, c::EFFECT_REMOVE_RACE, c::EFFECT_CHANGE_RACE], |k| &mut k.temp_race)
    }

    /// Level or rank: `rank` selects which of the two upstream functions runs.
    fn level_or_rank(&mut self, card: CardId, rank: bool) -> u32 {
        let i = card.0 as usize;
        let (kind, status) = (self.cards[i].data.card_type, u64::from(self.cards[i].status));
        let (xyz, link) = (kind & c::TYPE_XYZ as u32 != 0, kind & c::TYPE_LINK as u32 != 0);
        let s_mode = self.affected(card, c::EFFECT_RANK_LEVEL_S) || self.affected(card, c::EFFECT_LEVEL_RANK_S);
        if rank {
            let level_as_rank = self.affected(card, c::EFFECT_LEVEL_RANK) || self.affected(card, c::EFFECT_LEVEL_RANK_S);
            if ((!xyz || status & c::STATUS_NO_LEVEL != 0) && !level_as_rank) || link {
                return 0;
            }
            if u64::from(self.cards[i].location) & c::LOCATION_MZONE == 0 {
                return self.cards[i].data.level;
            }
        } else {
            let rank_as_level = self.affected(card, c::EFFECT_RANK_LEVEL) || self.affected(card, c::EFFECT_RANK_LEVEL_S);
            if (xyz && !rank_as_level) || link || status & c::STATUS_NO_LEVEL != 0 {
                return 0;
            }
            if kind & c::TYPE_MONSTER as u32 == 0 && self.card_get_type(card) & c::TYPE_MONSTER as u32 == 0 && !self.affected(card, c::EFFECT_PRE_MONSTER) {
                return 0;
            }
        }
        let guard = |k: &mut crate::card::Card| if rank { k.temp_rank } else { k.temp_level };
        let cur = guard(&mut self.cards[i]);
        if cur != u32::MAX {
            return cur;
        }
        let set_guard = |k: &mut crate::card::Card, v: u32| if rank { k.temp_rank = v } else { k.temp_level = v };
        let mut value = i64::from(self.cards[i].data.level);
        let printed_level = self.cards[i].data.level;
        set_guard(&mut self.cards[i], printed_level);
        let codes: &[(u64, bool)] = if s_mode {
            &[(c::EFFECT_UPDATE_RANK, false), (c::EFFECT_UPDATE_LEVEL, false), (c::EFFECT_CHANGE_RANK, false), (c::EFFECT_CHANGE_LEVEL, false), (c::EFFECT_CHANGE_RANK_FINAL, false), (c::EFFECT_CHANGE_LEVEL_FINAL, true)]
        } else if rank {
            &[(c::EFFECT_UPDATE_RANK, false), (c::EFFECT_CHANGE_RANK, false), (c::EFFECT_CHANGE_RANK_FINAL, true)]
        } else {
            &[(c::EFFECT_UPDATE_LEVEL, false), (c::EFFECT_CHANGE_LEVEL, false), (c::EFFECT_CHANGE_LEVEL_FINAL, true)]
        };
        let mut effects = Vec::new();
        for &(code, sort) in codes {
            effects.extend(self.card_filter_effect(card, u32::try_from(code).unwrap(), sort));
        }
        let (mut up, mut upc) = (0i64, 0i64);
        for e in effects {
            let (code, kind, single_range) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.kind, d.flag[0] & 0x20000 != 0)
            };
            let v = self.effect_get_value(e, Some(card), &[]);
            if code == c::EFFECT_UPDATE_RANK || code == c::EFFECT_UPDATE_LEVEL {
                if kind & (c::EFFECT_TYPE_SINGLE as u16) != 0 && !single_range {
                    up += v;
                } else {
                    upc += v;
                }
            } else if code == c::EFFECT_CHANGE_RANK || code == c::EFFECT_CHANGE_LEVEL {
                value = v;
                up = 0;
            } else if code == c::EFFECT_CHANGE_RANK_FINAL || code == c::EFFECT_CHANGE_LEVEL_FINAL {
                value = v;
                up = 0;
                upc = 0;
            }
            set_guard(&mut self.cards[i], (value + up + upc) as u32);
        }
        value += up + upc;
        if value < 1 && self.card_get_type(card) & c::TYPE_MONSTER as u32 != 0 && !self.affected(card, c::EFFECT_ALLOW_NEGATIVE) {
            value = 1;
        }
        set_guard(&mut self.cards[i], u32::MAX);
        value as u32
    }

    /// Upstream: `card::get_level`.
    pub(crate) fn card_get_level(&mut self, card: CardId) -> u32 {
        self.level_or_rank(card, false)
    }

    /// Upstream: `card::get_rank`.
    pub(crate) fn card_get_rank(&mut self, card: CardId) -> u32 {
        self.level_or_rank(card, true)
    }
}
