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
}
