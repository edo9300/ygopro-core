//! Card properties as the scripts see them: the printed value changed by the continuous effects
//! registered on the card. Upstream: `card::get_code`, `card::get_type` and friends.

use crate::api::{Duel, Host};
use crate::ids::{CardId, EffectId};
use crate::types::constants as c;

/// The `(scard, sumtype, playerid)` summon context some property getters take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SummonCtx {
    /// The card being summoned, if any.
    pub scard: Option<CardId>,
    /// The summon type (0 for none).
    pub sumtype: u64,
    /// The summoning player (`PLAYER_NONE` for none).
    pub player: u8,
}

impl SummonCtx {
    /// No summon context: what the getters' default arguments give.
    pub(crate) const NONE: Self = Self {
        scard: None,
        sumtype: 0,
        player: 2,
    };
}
const FLAG_SINGLE_RANGE: u32 = 0x0002_0000;
const FLAG_DELAY: u32 = 0x0001_0000;
const FLAG_REPEAT: u32 = 0x0020_0000;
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

impl Duel {
    fn last_plain_add_code(&mut self, card: CardId) -> Option<EffectId> {
        let effects =
            self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_CODE).unwrap(), true);
        effects
            .into_iter()
            .rev()
            .find(|&e| self.effects[e.0 as usize].operation == 0)
    }

    /// Upstream: `card::get_code`: the current card name.
    pub(crate) fn card_get_code(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        if let Some(v) = self.cards[i].assume.get(&1) {
            return *v as u32;
        }
        if self.cards[i].temp_code != u32::MAX {
            return self.cards[i].temp_code;
        }
        let base = self.cards[i].data.code;
        let mut code = base;
        self.cards[i].temp_code = base;
        let changes =
            self.card_filter_effect(card, u32::try_from(c::EFFECT_CHANGE_CODE).unwrap(), true);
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
        if code != other {
            other
        } else {
            0
        }
    }

    /// Upstream: the `previous.*` recording of `SendTo` (case 2), for a card that is on the field.
    pub(crate) fn card_record_previous(&mut self, card: CardId) {
        let i = card.0 as usize;
        let mut prev = crate::card::PrevState::default();
        let on_mzone = u64::from(self.cards[i].location) & c::LOCATION_MZONE != 0;
        if u64::from(self.cards[i].position) & c::POS_FACEUP != 0 {
            prev.code = self.card_get_code(card);
            prev.code2 = self.card_get_another_code(card);
            prev.card_type = self.card_get_type(card);
            if on_mzone {
                prev.level = self.card_get_level(card);
                prev.rank = self.card_get_rank(card);
                prev.attribute = self.card_get_attribute(card);
                prev.race = self.card_get_race(card);
                prev.attack = self.card_get_attack(card);
                prev.defense = self.card_get_defense(card);
            } else {
                let old = &self.cards[i].prev_state;
                (
                    prev.level,
                    prev.rank,
                    prev.attribute,
                    prev.race,
                    prev.attack,
                    prev.defense,
                ) = (
                    old.level,
                    old.rank,
                    old.attribute,
                    old.race,
                    old.attack,
                    old.defense,
                );
            }
        } else {
            let adds =
                self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_CODE).unwrap(), true);
            let d = &self.cards[i].data;
            prev.code = if d.alias != 0 && adds.is_empty() {
                d.alias
            } else {
                d.code
            };
            prev.card_type = d.card_type;
            prev.level = d.level;
            prev.rank = d.level;
            prev.attribute = d.attribute;
            prev.race = d.race;
            prev.attack = d.attack;
            prev.defense = d.defense;
            if let Some(&last) = adds.last() {
                prev.code2 =
                    u32::try_from(self.effect_get_value(last, Some(card), &[])).unwrap_or(0);
            }
        }
        for e in self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_SETCODE).unwrap(), true)
        {
            prev.setcodes
                .push(self.effect_get_value(e, Some(card), &[]) as u16);
        }
        prev.setcodes.sort_unstable();
        prev.setcodes.dedup();
        self.cards[i].prev_state = prev;
    }

    /// Upstream: `card::get_pre_set_card`.
    pub(crate) fn card_get_pre_set_card(&mut self, card: CardId) -> Vec<u16> {
        let i = card.0 as usize;
        let prev = self.cards[i].prev_state.clone();
        let mut set: Vec<u16> = if prev.code != self.cards[i].data.code {
            self.host_mut()
                .card_data(prev.code)
                .map(|d| d.setcodes)
                .unwrap_or_default()
        } else {
            self.cards[i].data.setcodes.clone()
        };
        set.extend(prev.setcodes);
        if prev.code2 != 0 {
            if let Some(d) = self.host_mut().card_data(prev.code2) {
                set.extend(d.setcodes);
            }
        }
        set
    }

    /// Upstream: `card::get_set_card`: the current archetype setcodes.
    pub(crate) fn card_get_set_card(&mut self, card: CardId) -> Vec<u16> {
        let code = self.card_get_code(card);
        let mut set: Vec<u16> = if code != self.cards[card.0 as usize].data.code {
            self.host_mut()
                .card_data(code)
                .map(|d| d.setcodes)
                .unwrap_or_default()
        } else {
            self.cards[card.0 as usize].data.setcodes.clone()
        };
        for e in self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_SETCODE).unwrap(), true)
        {
            if self.effects[e.0 as usize].operation != 0 {
                continue;
            }
            let mut value = u64::try_from(self.effect_get_value(e, Some(card), &[])).unwrap_or(0);
            while value > 0 {
                set.push((value & 0xffff) as u16);
                value >>= 16;
            }
        }
        let code2 = self.card_get_another_code(card);
        if code2 != 0 {
            if let Some(d) = self.host_mut().card_data(code2) {
                set.extend(d.setcodes);
            }
        }
        set
    }

    /// Upstream: `card::get_summon_code`: the codes the card has for the summon context.
    pub(crate) fn card_get_summon_codes(&mut self, card: CardId, ctx: SummonCtx) -> Vec<u32> {
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_ADD_CODE, false),
                (c::EFFECT_REMOVE_CODE, false),
                (c::EFFECT_CHANGE_CODE, true),
            ],
        );
        let mut codes = std::collections::BTreeSet::new();
        let mut changed = false;
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation == 0 || !self.summon_condition(operation, ctx) {
                continue;
            }
            let value =
                u32::try_from(self.effect_get_value(e, Some(card), &[]) & 0xffff_ffff).unwrap_or(0);
            if code == c::EFFECT_ADD_CODE {
                codes.insert(value);
            } else if code == c::EFFECT_REMOVE_CODE {
                codes.remove(&value);
            } else {
                codes.clear();
                codes.insert(value);
                changed = true;
            }
        }
        if !changed {
            codes.insert(self.card_get_code(card));
            let another = self.card_get_another_code(card);
            if another != 0 {
                codes.insert(another);
            }
        }
        codes.into_iter().collect()
    }

    /// The code set of `Card.IsSummonCode` (upstream: `LUA_FUNCTION(IsSummonCode)`): the current names, then every conditional
    /// `EFFECT_ADD_CODE` inserts, `EFFECT_REMOVE_CODE` removes and `EFFECT_CHANGE_CODE` replaces (unlike `get_summon_code`, the
    /// current names are in the set before the effects run).
    pub(crate) fn card_is_summon_code_set(
        &mut self,
        card: CardId,
        ctx: SummonCtx,
    ) -> std::collections::BTreeSet<u32> {
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_ADD_CODE, false),
                (c::EFFECT_REMOVE_CODE, false),
                (c::EFFECT_CHANGE_CODE, true),
            ],
        );
        let mut codes = std::collections::BTreeSet::new();
        codes.insert(self.card_get_code(card));
        let another = self.card_get_another_code(card);
        if another != 0 {
            codes.insert(another);
        }
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation == 0 || !self.summon_condition(operation, ctx) {
                continue;
            }
            let value =
                u32::try_from(self.effect_get_value(e, Some(card), &[]) & 0xffff_ffff).unwrap_or(0);
            if code == c::EFFECT_ADD_CODE {
                codes.insert(value);
            } else if code == c::EFFECT_REMOVE_CODE {
                codes.remove(&value);
            } else {
                codes.clear();
                codes.insert(value);
            }
        }
        codes
    }

    /// Upstream: `card::get_summon_set_card`.
    pub(crate) fn card_get_summon_set_card(&mut self, card: CardId, ctx: SummonCtx) -> Vec<u16> {
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_ADD_CODE, false),
                (c::EFFECT_REMOVE_CODE, false),
                (c::EFFECT_CHANGE_CODE, true),
            ],
        );
        let mut codes = std::collections::BTreeSet::new();
        let mut changed = false;
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation == 0 || !self.summon_condition(operation, ctx) {
                continue;
            }
            let value =
                u32::try_from(self.effect_get_value(e, Some(card), &[]) & 0xffff_ffff).unwrap_or(0);
            if code == c::EFFECT_ADD_CODE {
                codes.insert(value);
            } else if code == c::EFFECT_REMOVE_CODE {
                codes.remove(&value);
            } else {
                codes.clear();
                codes.insert(value);
                changed = true;
            }
        }
        let mut sets: Vec<u16> = Vec::new();
        for code in codes {
            if let Some(d) = self.host_mut().card_data(code) {
                sets.extend(d.setcodes);
            }
        }
        let mut effects =
            self.card_filter_effect(card, u32::try_from(c::EFFECT_ADD_SETCODE).unwrap(), false);
        effects.extend(self.card_filter_effect(
            card,
            u32::try_from(c::EFFECT_CHANGE_SETCODE).unwrap(),
            true,
        ));
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation == 0 || !self.summon_condition(operation, ctx) {
                continue;
            }
            let value = (self.effect_get_value(e, Some(card), &[]) & 0xffff) as u16;
            if code == c::EFFECT_CHANGE_SETCODE {
                sets.clear();
                changed = true;
            }
            sets.push(value);
        }
        if !changed {
            sets.extend(self.card_get_set_card(card));
        }
        sets.sort_unstable();
        sets.dedup();
        sets
    }

    /// Upstream: `card::get_type()` (no summon context).
    pub(crate) fn card_get_type(&mut self, card: CardId) -> u32 {
        self.card_get_type_ctx(card, SummonCtx::NONE)
    }

    /// Upstream: `card::get_type(scard, sumtype, playerid)`.
    pub(crate) fn card_get_type_ctx(&mut self, card: CardId, ctx: SummonCtx) -> u32 {
        let i = card.0 as usize;
        if let Some(v) = self.cards[i].assume.get(&2) {
            return *v as u32;
        }
        let c_ = &self.cards[i];
        let where_ = u64::from(c_.location);
        if where_ & (c::LOCATION_ONFIELD | c::LOCATION_HAND | c::LOCATION_GRAVE) == 0 {
            return c_.data.card_type;
        }
        if c_.location == crate::field::SZONE && c_.pzone && ctx.sumtype == 0 {
            return (c::TYPE_PENDULUM + c::TYPE_SPELL) as u32;
        }
        if c_.temp_type != u32::MAX {
            return c_.temp_type;
        }
        let mut kind = c_.data.card_type;
        let mut alt = if ctx.sumtype != 0 && c_.location == crate::field::SZONE {
            kind
        } else {
            0
        };
        let mut changed = false;
        self.cards[i].temp_type = kind;
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_ADD_TYPE, false),
                (c::EFFECT_REMOVE_TYPE, false),
                (c::EFFECT_CHANGE_TYPE, true),
            ],
        );
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            // effects that carry an operation (summon-conditional) apply only with a summon type, and then
            // only when their operation accepts the summon context
            if operation != 0 && (ctx.sumtype == 0 || !self.summon_condition(operation, ctx)) {
                continue;
            }
            let value = u32::try_from(
                self.effect_get_value(e, Some(card), &[i64::from(ctx.player)]) & 0xffff_ffff,
            )
            .unwrap_or(0);
            if operation != 0 {
                if code == c::EFFECT_ADD_TYPE {
                    alt |= value;
                } else if code == c::EFFECT_REMOVE_TYPE {
                    alt &= !value;
                } else {
                    alt = value;
                    changed = true;
                }
                continue;
            }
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
        kind |= alt;
        if changed {
            kind = alt;
        }
        kind
    }

    /// `check_condition(peffect->operation, 3)` with `(scard, sumtype, playerid)`.
    fn summon_condition(&mut self, operation: i32, ctx: SummonCtx) -> bool {
        self.check_condition_args(
            operation,
            &[
                crate::effects::CArg::OptCard(ctx.scard),
                crate::effects::CArg::Int(ctx.sumtype as i64),
                crate::effects::CArg::Int(i64::from(ctx.player)),
            ],
        )
    }

    fn affected(&mut self, card: CardId, code: u64) -> bool {
        self.card_is_affected_by_effect(card, u32::try_from(code).unwrap())
            .is_some()
    }

    fn is_monster_now(&mut self, card: CardId) -> bool {
        self.cards[card.0 as usize].data.card_type & c::TYPE_MONSTER as u32 != 0
            || self.card_get_type(card) & c::TYPE_MONSTER as u32 != 0
            || self.affected(card, c::EFFECT_PRE_MONSTER)
    }

    /// The add / remove / change pattern shared by attribute and race (no summon context).
    fn bitfield_property(
        &mut self,
        card: CardId,
        base: u64,
        codes: [u64; 3],
        temp: fn(&mut crate::card::Card) -> &mut u64,
        ctx: SummonCtx,
    ) -> u64 {
        let i = card.0 as usize;
        *temp(&mut self.cards[i]) = base;
        let effects = self.card_filter_effects(
            card,
            &[(codes[0], false), (codes[1], false), (codes[2], true)],
        );
        let (mut value, mut alt, mut changed) = (base, 0u64, false);
        for e in effects {
            let (code, operation) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.operation)
            };
            if operation != 0 && (ctx.sumtype == 0 || !self.summon_condition(operation, ctx)) {
                continue;
            }
            let v = self
                .effect_get_value(e, Some(card), &[i64::from(ctx.player)])
                .cast_unsigned();
            if operation != 0 {
                if code == codes[0] {
                    alt |= v;
                } else if code == codes[1] {
                    alt &= !v;
                } else if code == codes[2] {
                    alt = v;
                    changed = true;
                }
                continue;
            }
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
        value |= alt;
        if changed {
            value = alt;
        }
        value
    }

    /// Upstream: `card::get_attribute()` (no summon context).
    pub(crate) fn card_get_attribute(&mut self, card: CardId) -> u32 {
        self.card_get_attribute_ctx(card, SummonCtx::NONE)
    }

    /// Upstream: `card::get_attribute(scard, sumtype, playerid)`.
    pub(crate) fn card_get_attribute_ctx(&mut self, card: CardId, ctx: SummonCtx) -> u32 {
        let i = card.0 as usize;
        if let Some(v) = self.cards[i].assume.get(&5) {
            return *v as u32;
        }
        if !self.is_monster_now(card) {
            return 0;
        }
        if self.cards[i].temp_attribute != u64::MAX {
            return self.cards[i].temp_attribute as u32;
        }
        let base = u64::from(self.cards[i].data.attribute);
        let codes = [
            c::EFFECT_ADD_ATTRIBUTE,
            c::EFFECT_REMOVE_ATTRIBUTE,
            c::EFFECT_CHANGE_ATTRIBUTE,
        ];
        self.bitfield_property(card, base, codes, |k| &mut k.temp_attribute, ctx) as u32
    }

    /// Upstream: `card::get_race()` (no summon context).
    pub(crate) fn card_get_race(&mut self, card: CardId) -> u64 {
        self.card_get_race_ctx(card, SummonCtx::NONE)
    }

    /// Upstream: `card::get_race(scard, sumtype, playerid)`.
    pub(crate) fn card_get_race_ctx(&mut self, card: CardId, ctx: SummonCtx) -> u64 {
        let i = card.0 as usize;
        if let Some(v) = self.cards[i].assume.get(&6) {
            return *v;
        }
        if !self.is_monster_now(card) {
            return 0;
        }
        if self.cards[i].temp_race != u64::MAX {
            return self.cards[i].temp_race;
        }
        let base = self.cards[i].data.race;
        self.bitfield_property(
            card,
            base,
            [
                c::EFFECT_ADD_RACE,
                c::EFFECT_REMOVE_RACE,
                c::EFFECT_CHANGE_RACE,
            ],
            |k| &mut k.temp_race,
            ctx,
        )
    }

    /// Level or rank: `rank` selects which of the two upstream functions runs.
    fn level_or_rank(&mut self, card: CardId, rank: bool) -> u32 {
        let i = card.0 as usize;
        let (kind, status) = (
            self.cards[i].data.card_type,
            u64::from(self.cards[i].status),
        );
        let (xyz, link) = (
            kind & c::TYPE_XYZ as u32 != 0,
            kind & c::TYPE_LINK as u32 != 0,
        );
        let s_mode = self.affected(card, c::EFFECT_RANK_LEVEL_S)
            || self.affected(card, c::EFFECT_LEVEL_RANK_S);
        if rank {
            let level_as_rank = self.affected(card, c::EFFECT_LEVEL_RANK)
                || self.affected(card, c::EFFECT_LEVEL_RANK_S);
            if ((!xyz || status & c::STATUS_NO_LEVEL != 0) && !level_as_rank) || link {
                return 0;
            }
            if let Some(v) = self.cards[i].assume.get(&4) {
                return *v as u32;
            }
            if u64::from(self.cards[i].location) & c::LOCATION_MZONE == 0 {
                return self.cards[i].data.level;
            }
        } else {
            let rank_as_level = self.affected(card, c::EFFECT_RANK_LEVEL)
                || self.affected(card, c::EFFECT_RANK_LEVEL_S);
            if (xyz && !rank_as_level) || link || status & c::STATUS_NO_LEVEL != 0 {
                return 0;
            }
            if kind & c::TYPE_MONSTER as u32 == 0
                && self.card_get_type(card) & c::TYPE_MONSTER as u32 == 0
                && !self.affected(card, c::EFFECT_PRE_MONSTER)
            {
                return 0;
            }
            if let Some(v) = self.cards[i].assume.get(&3) {
                return *v as u32;
            }
        }
        let guard = |k: &mut crate::card::Card| if rank { k.temp_rank } else { k.temp_level };
        let cur = guard(&mut self.cards[i]);
        if cur != u32::MAX {
            return cur;
        }
        let set_guard = |k: &mut crate::card::Card, v: u32| {
            if rank {
                k.temp_rank = v
            } else {
                k.temp_level = v
            }
        };
        let mut value = i64::from(self.cards[i].data.level);
        let printed_level = self.cards[i].data.level;
        set_guard(&mut self.cards[i], printed_level);
        let codes: &[(u64, bool)] = if s_mode {
            &[
                (c::EFFECT_UPDATE_RANK, false),
                (c::EFFECT_UPDATE_LEVEL, false),
                (c::EFFECT_CHANGE_RANK, false),
                (c::EFFECT_CHANGE_LEVEL, false),
                (c::EFFECT_CHANGE_RANK_FINAL, false),
                (c::EFFECT_CHANGE_LEVEL_FINAL, true),
            ]
        } else if rank {
            &[
                (c::EFFECT_UPDATE_RANK, false),
                (c::EFFECT_CHANGE_RANK, false),
                (c::EFFECT_CHANGE_RANK_FINAL, true),
            ]
        } else {
            &[
                (c::EFFECT_UPDATE_LEVEL, false),
                (c::EFFECT_CHANGE_LEVEL, false),
                (c::EFFECT_CHANGE_LEVEL_FINAL, true),
            ]
        };
        let effects = self.card_filter_effects(card, codes);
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
        if value < 1
            && self.card_get_type(card) & c::TYPE_MONSTER as u32 != 0
            && !self.affected(card, c::EFFECT_ALLOW_NEGATIVE)
        {
            value = 1;
        }
        set_guard(&mut self.cards[i], u32::MAX);
        value as u32
    }

    /// Upstream: `card::get_synchro_level`.
    pub(crate) fn card_synchro_level(&mut self, card: CardId, scard: Option<CardId>) -> u32 {
        let kind = self.cards[card.0 as usize].data.card_type;
        let status = u64::from(self.cards[card.0 as usize].status);
        let rank_level = self.affected(card, c::EFFECT_RANK_LEVEL)
            || self.affected(card, c::EFFECT_RANK_LEVEL_S);
        if (kind & c::TYPE_LINK as u32 != 0 && !self.affected(card, c::EFFECT_SYNCHRO_LEVEL))
            || ((kind & c::TYPE_XYZ as u32 != 0 || status & c::STATUS_NO_LEVEL != 0) && !rank_level)
        {
            return 0;
        }
        match self
            .card_filter_effect(card, c::EFFECT_SYNCHRO_LEVEL as u32, true)
            .first()
            .copied()
        {
            Some(e) => self
                .effect_get_values_cards(e, &[scard])
                .first()
                .copied()
                .unwrap_or(0) as u32,
            None => self.card_get_level(card),
        }
    }

    /// Upstream: `card::get_ritual_level`.
    pub(crate) fn card_ritual_level(&mut self, card: CardId, scard: Option<CardId>) -> u32 {
        let kind = self.cards[card.0 as usize].data.card_type;
        let status = u64::from(self.cards[card.0 as usize].status);
        let rank_level = self.affected(card, c::EFFECT_RANK_LEVEL)
            || self.affected(card, c::EFFECT_RANK_LEVEL_S);
        if kind & c::TYPE_LINK as u32 != 0
            || ((kind & c::TYPE_XYZ as u32 != 0 || status & c::STATUS_NO_LEVEL != 0) && !rank_level)
        {
            return 0;
        }
        match self
            .card_filter_effect(card, c::EFFECT_RITUAL_LEVEL as u32, true)
            .first()
            .copied()
        {
            Some(e) => self
                .effect_get_values_cards(e, &[scard])
                .first()
                .copied()
                .unwrap_or(0) as u32,
            None => self.card_get_level(card),
        }
    }

    /// Upstream: `card::check_xyz_level`.
    pub(crate) fn card_check_xyz_level(
        &mut self,
        card: CardId,
        xyz: Option<CardId>,
        lv: u32,
    ) -> bool {
        if u64::from(self.cards[card.0 as usize].status) & c::STATUS_NO_LEVEL != 0 {
            return false;
        }
        for e in self.card_filter_effect(card, c::EFFECT_XYZ_LEVEL as u32, true) {
            let res = self.effect_get_values_cards(e, &[Some(card), xyz]);
            if res.len() == 1 {
                let lev = res[0] as u32;
                if lev & 0xfff == lv || (lev >> 16) & 0xfff == lv {
                    return true;
                }
            } else if res.contains(&i64::from(lv)) {
                return true;
            }
        }
        self.card_get_level(card) == lv
    }

    /// Upstream: `card::get_level`.
    pub(crate) fn card_get_level(&mut self, card: CardId) -> u32 {
        self.level_or_rank(card, false)
    }

    /// Upstream: `card::get_rank`.
    /// Upstream: `card::get_lscale` / `card::get_rscale`: outside the Pendulum Zone the printed
    /// scale; inside it the update and change effects apply.
    pub(crate) fn card_get_scale(&mut self, card: CardId, left: bool) -> u32 {
        let i = card.0 as usize;
        let side = usize::from(!left);
        let printed = if left {
            self.cards[i].data.left_scale
        } else {
            self.cards[i].data.right_scale
        };
        let k = &self.cards[i];
        if !(k.location == crate::field::SZONE && k.pzone) {
            return printed;
        }
        if k.temp_scale[side] != u32::MAX {
            return k.temp_scale[side];
        }
        let (update, change) = if left {
            (c::EFFECT_UPDATE_LSCALE, c::EFFECT_CHANGE_LSCALE)
        } else {
            (c::EFFECT_UPDATE_RSCALE, c::EFFECT_CHANGE_RSCALE)
        };
        let mut scale = i64::from(printed);
        self.cards[i].temp_scale[side] = printed;
        let effects = self.card_filter_effects(card, &[(update, false), (change, true)]);
        let (mut up, mut upc) = (0i64, 0i64);
        for e in effects {
            let (code, kind, flags) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), u64::from(d.kind), d.flag[0])
            };
            let v = i64::from(self.stat_value(e, card));
            if code == update {
                if kind & c::EFFECT_TYPE_SINGLE != 0
                    && flags & crate::chain::eflag::SINGLE_RANGE == 0
                {
                    up += v;
                } else {
                    upc += v;
                }
            } else {
                scale = v;
                up = 0;
            }
            self.cards[i].temp_scale[side] = scale as u32;
        }
        scale += up + upc;
        self.cards[i].temp_scale[side] = u32::MAX;
        scale as u32
    }

    /// Upstream: `card::get_link`.
    pub(crate) fn card_get_link(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        if self.cards[i].data.card_type & c::TYPE_LINK as u32 == 0
            || u64::from(self.cards[i].status) & c::STATUS_NO_LEVEL != 0
        {
            return 0;
        }
        if let Some(v) = self.cards[i].assume.get(&9) {
            return *v as u32;
        }
        if u64::from(self.cards[i].location) & c::LOCATION_MZONE == 0 {
            return self.cards[i].data.level;
        }
        if self.cards[i].temp_link != u32::MAX {
            return self.cards[i].temp_link;
        }
        let mut link = i64::from(self.cards[i].data.level);
        self.cards[i].temp_link = link as u32;
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_UPDATE_LINK, false),
                (c::EFFECT_CHANGE_LINK, false),
                (c::EFFECT_CHANGE_LINK_FINAL, true),
            ],
        );
        let (mut up, mut upc) = (0i64, 0i64);
        for e in effects {
            let (code, kind, single_range) = {
                let d = &self.effects[e.0 as usize];
                (
                    u64::from(d.code),
                    u64::from(d.kind),
                    d.flag[0] & crate::chain::eflag::SINGLE_RANGE != 0,
                )
            };
            let v = i64::from(self.stat_value(e, card));
            if code == c::EFFECT_UPDATE_LINK {
                if kind & c::EFFECT_TYPE_SINGLE != 0 && !single_range {
                    up += v;
                } else {
                    upc += v;
                }
            } else if code == c::EFFECT_CHANGE_LINK {
                link = v;
                up = 0;
            } else {
                link = v;
                up = 0;
                upc = 0;
            }
            self.cards[i].temp_link = (link + up + upc) as u32;
        }
        link += up + upc;
        if link < 1
            && self.card_get_type(card) & c::TYPE_MONSTER as u32 != 0
            && !self.affected(card, c::EFFECT_ALLOW_NEGATIVE)
        {
            link = 1;
        }
        self.cards[i].temp_link = u32::MAX;
        link as u32
    }

    /// Upstream: `card::get_link_marker` (effects applied, rotated for defense position on the field).
    pub(crate) fn card_get_link_marker(&mut self, card: CardId) -> u32 {
        let i = card.0 as usize;
        let on_field = u64::from(self.cards[i].location) & c::LOCATION_ONFIELD != 0;
        if self.cards[i].position & c::POS_FACEDOWN as u32 != 0 && on_field {
            return 0;
        }
        if let Some(v) = self.cards[i].assume.get(&10) {
            return *v as u32;
        }
        if self.card_get_type(card) & c::TYPE_LINK as u32 == 0 {
            return 0;
        }
        if self.cards[i].temp_link_marker != u32::MAX {
            return self.cards[i].temp_link_marker;
        }
        let mut marker = self.cards[i].data.link_marker;
        self.cards[i].temp_link_marker = marker;
        let effects = self.card_filter_effects(
            card,
            &[
                (c::EFFECT_ADD_LINKMARKER, false),
                (c::EFFECT_REMOVE_LINKMARKER, false),
                (c::EFFECT_CHANGE_LINKMARKER, true),
            ],
        );
        for e in effects {
            let code = u64::from(self.effects[e.0 as usize].code);
            let v = self.effect_get_value(e, Some(card), &[]) as u32;
            if code == c::EFFECT_ADD_LINKMARKER {
                marker |= v;
            } else if code == c::EFFECT_REMOVE_LINKMARKER {
                marker &= !v;
            } else {
                marker = v;
            }
            self.cards[i].temp_link_marker = marker;
        }
        self.cards[i].temp_link_marker = u32::MAX;
        if self.cards[i].position & c::POS_ATTACK as u32 == 0 && on_field {
            marker = crate::card::Card::rotate_link_marker(marker);
        }
        marker
    }

    pub(crate) fn card_get_rank(&mut self, card: CardId) -> u32 {
        self.level_or_rank(card, true)
    }

    fn stat_value(&mut self, e: EffectId, card: CardId) -> i32 {
        self.effect_get_value(e, Some(card), &[]) as i32
    }

    /// Effects of `codes` on the card in id order. Upstream: repeated `filter_effect(.., FALSE)`
    /// followed by `std::sort(effect_sort_id)`.
    fn stat_effects(&mut self, card: CardId, codes: &[u64]) -> Vec<EffectId> {
        let mut out = Vec::new();
        for &code in codes {
            out.extend(self.card_filter_effect(card, u32::try_from(code).unwrap(), false));
        }
        out.sort_by_key(|e| self.effects[e.0 as usize].id);
        out
    }

    /// Whether the stat getters apply to this card at all, and the printed value they return
    /// when they do not go through the effect pipeline: `Err(value)` means "return `value`".
    fn stat_gate(&mut self, card: CardId, printed: i32) -> Result<(), i32> {
        if !self.is_monster_now(card) {
            return Err(0);
        }
        let k = &self.cards[card.0 as usize];
        let hidden = c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP;
        if u64::from(k.location) != c::LOCATION_MZONE || u64::from(k.status) & hidden != 0 {
            return Err(printed);
        }
        Ok(())
    }

    /// Splits off the continuous `SET_BASE_*` effects, which apply first. Returns the remaining
    /// effects; `batk` / `bdef` are updated in place and `on_base_attack` / `on_base_defense`
    /// mirror upstream's `temp.base_*` updates.
    fn apply_continuous_bases(
        &mut self,
        card: CardId,
        mut effects: Vec<EffectId>,
        batk: &mut i32,
        bdef: &mut i32,
        temp_slot_for_atk: Option<usize>,
        temp_slot_for_def: Option<usize>,
    ) -> Vec<EffectId> {
        let mut i = 0;
        while i < effects.len() {
            let (code, kind, single_range) = {
                let d = &self.effects[effects[i].0 as usize];
                (
                    u64::from(d.code),
                    d.kind,
                    d.flag[0] & FLAG_SINGLE_RANGE != 0,
                )
            };
            if kind & (c::EFFECT_TYPE_SINGLE as u16) == 0 || single_range {
                if code == c::EFFECT_SET_BASE_ATTACK {
                    *batk = self.stat_value(effects[i], card).max(0);
                    if let Some(s) = temp_slot_for_atk {
                        self.cards[card.0 as usize].temp_stats[s] = *batk;
                    }
                    effects.remove(i);
                    continue;
                }
                if code == c::EFFECT_SET_BASE_DEFENSE {
                    *bdef = self.stat_value(effects[i], card).max(0);
                    if let Some(s) = temp_slot_for_def {
                        self.cards[card.0 as usize].temp_stats[s] = *bdef;
                    }
                    effects.remove(i);
                    continue;
                }
            }
            i += 1;
        }
        effects
    }

    fn printed_stats(&self, card: CardId) -> (i32, i32) {
        let d = &self.cards[card.0 as usize].data;
        (d.attack.max(0), d.defense.max(0))
    }

    /// Upstream: `card::get_base_attack`.
    pub(crate) fn card_get_base_attack(&mut self, card: CardId) -> i32 {
        let i = card.0 as usize;
        let printed = self.cards[i].data.attack;
        if let Err(v) = self.stat_gate(card, printed) {
            return v;
        }
        if self.cards[i].temp_stats[0] != -1 {
            return self.cards[i].temp_stats[0];
        }
        let (mut batk, mut bdef) = self.printed_stats(card);
        self.cards[i].temp_stats[0] = batk;
        let link = self.cards[i].data.card_type & c::TYPE_LINK as u32 != 0;
        let mut swap = false;
        let mut effects = Vec::new();
        if !link {
            let s = self.card_filter_effect(
                card,
                u32::try_from(c::EFFECT_SWAP_BASE_AD).unwrap(),
                false,
            );
            swap = !s.is_empty();
            effects.extend(s);
        }
        effects.extend(self.card_filter_effect(
            card,
            u32::try_from(c::EFFECT_SET_BASE_ATTACK).unwrap(),
            false,
        ));
        if swap {
            effects.extend(self.card_filter_effect(
                card,
                u32::try_from(c::EFFECT_SET_BASE_DEFENSE).unwrap(),
                false,
            ));
        }
        effects.sort_by_key(|e| self.effects[e.0 as usize].id);
        let effects =
            self.apply_continuous_bases(card, effects, &mut batk, &mut bdef, Some(0), None);
        for e in effects {
            let code = u64::from(self.effects[e.0 as usize].code);
            if code == c::EFFECT_SET_BASE_ATTACK {
                batk = self.stat_value(e, card).max(0);
            } else if code == c::EFFECT_SET_BASE_DEFENSE {
                bdef = self.stat_value(e, card).max(0);
            } else if code == c::EFFECT_SWAP_BASE_AD {
                std::mem::swap(&mut batk, &mut bdef);
            }
            self.cards[i].temp_stats[0] = batk;
        }
        self.cards[i].temp_stats[0] = -1;
        batk
    }

    /// Upstream: `card::get_base_defense`.
    pub(crate) fn card_get_base_defense(&mut self, card: CardId) -> i32 {
        let i = card.0 as usize;
        if self.cards[i].data.card_type & c::TYPE_LINK as u32 != 0 {
            return 0;
        }
        let printed = self.cards[i].data.defense;
        if let Err(v) = self.stat_gate(card, printed) {
            return v;
        }
        if self.cards[i].temp_stats[2] != -1 {
            return self.cards[i].temp_stats[2];
        }
        let (mut batk, mut bdef) = self.printed_stats(card);
        self.cards[i].temp_stats[2] = bdef;
        let s =
            self.card_filter_effect(card, u32::try_from(c::EFFECT_SWAP_BASE_AD).unwrap(), false);
        let swap = !s.is_empty();
        let mut effects = s;
        effects.extend(self.card_filter_effect(
            card,
            u32::try_from(c::EFFECT_SET_BASE_DEFENSE).unwrap(),
            false,
        ));
        if swap {
            effects.extend(self.card_filter_effect(
                card,
                u32::try_from(c::EFFECT_SET_BASE_ATTACK).unwrap(),
                false,
            ));
        }
        effects.sort_by_key(|e| self.effects[e.0 as usize].id);
        let effects =
            self.apply_continuous_bases(card, effects, &mut batk, &mut bdef, None, Some(2));
        for e in effects {
            let code = u64::from(self.effects[e.0 as usize].code);
            if code == c::EFFECT_SET_BASE_ATTACK {
                batk = self.stat_value(e, card).max(0);
            } else if code == c::EFFECT_SET_BASE_DEFENSE {
                bdef = self.stat_value(e, card).max(0);
            } else if code == c::EFFECT_SWAP_BASE_AD {
                std::mem::swap(&mut batk, &mut bdef);
            }
            self.cards[i].temp_stats[2] = bdef;
        }
        self.cards[i].temp_stats[2] = -1;
        bdef
    }

    /// Upstream: `card::get_attack`.
    pub(crate) fn card_get_attack(&mut self, card: CardId) -> i32 {
        let i = card.0 as usize;
        if let Some(v) = self.cards[i].assume.get(&7) {
            return *v as i32;
        }
        let printed = self.cards[i].data.attack;
        if let Err(v) = self.stat_gate(card, printed) {
            return v;
        }
        if self.cards[i].temp_stats[1] != -1 {
            return self.cards[i].temp_stats[1];
        }
        let (mut batk, mut bdef) = self.printed_stats(card);
        self.cards[i].temp_stats[0] = batk;
        self.cards[i].temp_stats[1] = batk;
        let link = self.cards[i].data.card_type & c::TYPE_LINK as u32 != 0;
        let mut codes = vec![
            c::EFFECT_UPDATE_ATTACK,
            c::EFFECT_SET_ATTACK,
            c::EFFECT_SET_ATTACK_FINAL,
            c::EFFECT_SWAP_ATTACK_FINAL,
            c::EFFECT_SET_BASE_ATTACK,
        ];
        if !link {
            codes.extend([
                c::EFFECT_SWAP_AD,
                c::EFFECT_SWAP_BASE_AD,
                c::EFFECT_SET_BASE_DEFENSE,
            ]);
        }
        let effects = self.stat_effects(card, &codes);
        let rev = self.affected(card, c::EFFECT_REVERSE_UPDATE);
        let effects =
            self.apply_continuous_bases(card, effects, &mut batk, &mut bdef, Some(0), None);
        self.cards[i].temp_stats[1] = batk;
        let (mut atk, mut up, mut upc, mut swap_final) = (-1i32, 0i32, 0i32, false);
        let (mut finals, mut finals_r) = (Vec::new(), Vec::new());
        for e in effects {
            let (code, kind, flag0) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.kind, d.flag[0])
            };
            let single = kind & (c::EFFECT_TYPE_SINGLE as u16) != 0;
            let single_range = flag0 & FLAG_SINGLE_RANGE != 0;
            match code {
                c::EFFECT_UPDATE_ATTACK => {
                    let v = self.stat_value(e, card);
                    if single && !single_range {
                        up = up.wrapping_add(v);
                    } else {
                        upc = upc.wrapping_add(v);
                    }
                }
                c::EFFECT_SET_ATTACK => {
                    atk = self.stat_value(e, card);
                    if !single {
                        up = 0;
                    }
                }
                c::EFFECT_SET_ATTACK_FINAL => {
                    if single && !single_range {
                        atk = self.stat_value(e, card);
                        up = 0;
                        upc = 0;
                    } else if flag0 & FLAG_DELAY == 0 {
                        finals.push(e);
                    } else {
                        finals_r.push(e);
                    }
                }
                c::EFFECT_SET_BASE_ATTACK => {
                    batk = self.stat_value(e, card).max(0);
                    atk = -1;
                }
                c::EFFECT_SWAP_ATTACK_FINAL => {
                    atk = self.stat_value(e, card);
                    up = 0;
                    upc = 0;
                }
                c::EFFECT_SET_BASE_DEFENSE => bdef = self.stat_value(e, card).max(0),
                c::EFFECT_SWAP_AD => swap_final = !swap_final,
                c::EFFECT_SWAP_BASE_AD => std::mem::swap(&mut batk, &mut bdef),
                _ => {}
            }
            self.cards[i].temp_stats[0] = batk;
            let base = if atk < 0 { batk } else { atk };
            let total = if rev {
                base.wrapping_sub(up).wrapping_sub(upc)
            } else {
                base.wrapping_add(up).wrapping_add(upc)
            };
            self.cards[i].temp_stats[1] = total.max(0);
        }
        for e in finals {
            self.cards[i].temp_stats[1] = self.stat_value(e, card);
        }
        if self.cards[i].temp_stats[3] == -1 {
            if swap_final {
                self.cards[i].temp_stats[1] = self.card_get_defense(card);
            }
            for e in finals_r {
                self.cards[i].temp_stats[1] = self.stat_value(e, card);
                if self.effects[e.0 as usize].flag[0] & FLAG_REPEAT != 0 {
                    self.cards[i].temp_stats[1] = self.stat_value(e, card);
                }
            }
        }
        let result = self.cards[i].temp_stats[1].max(0);
        self.cards[i].temp_stats[0] = -1;
        self.cards[i].temp_stats[1] = -1;
        result
    }

    /// Upstream: `card::get_defense`.
    pub(crate) fn card_get_defense(&mut self, card: CardId) -> i32 {
        let i = card.0 as usize;
        if self.cards[i].data.card_type & c::TYPE_LINK as u32 != 0 {
            return 0;
        }
        if let Some(v) = self.cards[i].assume.get(&8) {
            return *v as i32;
        }
        let printed = self.cards[i].data.defense;
        if let Err(v) = self.stat_gate(card, printed) {
            return v;
        }
        if self.cards[i].temp_stats[3] != -1 {
            return self.cards[i].temp_stats[3];
        }
        let (mut batk, mut bdef) = self.printed_stats(card);
        self.cards[i].temp_stats[2] = bdef;
        self.cards[i].temp_stats[3] = bdef;
        let codes = [
            c::EFFECT_SWAP_AD,
            c::EFFECT_UPDATE_DEFENSE,
            c::EFFECT_SET_DEFENSE,
            c::EFFECT_SET_DEFENSE_FINAL,
            c::EFFECT_SWAP_DEFENSE_FINAL,
            c::EFFECT_SWAP_BASE_AD,
            c::EFFECT_SET_BASE_ATTACK,
            c::EFFECT_SET_BASE_DEFENSE,
        ];
        let effects = self.stat_effects(card, &codes);
        let rev = self.affected(card, c::EFFECT_REVERSE_UPDATE);
        let effects =
            self.apply_continuous_bases(card, effects, &mut batk, &mut bdef, None, Some(2));
        self.cards[i].temp_stats[3] = bdef;
        let (mut def, mut up, mut upc, mut swap_final) = (-1i32, 0i32, 0i32, false);
        let (mut finals, mut finals_r) = (Vec::new(), Vec::new());
        for e in effects {
            let (code, kind, flag0) = {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.code), d.kind, d.flag[0])
            };
            let single = kind & (c::EFFECT_TYPE_SINGLE as u16) != 0;
            let single_range = flag0 & FLAG_SINGLE_RANGE != 0;
            match code {
                c::EFFECT_UPDATE_DEFENSE => {
                    let v = self.stat_value(e, card);
                    if single && !single_range {
                        up = up.wrapping_add(v);
                    } else {
                        upc = upc.wrapping_add(v);
                    }
                }
                c::EFFECT_SET_DEFENSE => {
                    def = self.stat_value(e, card);
                    if !single {
                        up = 0;
                    }
                }
                c::EFFECT_SET_DEFENSE_FINAL => {
                    if single && !single_range {
                        def = self.stat_value(e, card);
                        up = 0;
                        upc = 0;
                    } else if flag0 & FLAG_DELAY == 0 {
                        finals.push(e);
                    } else {
                        finals_r.push(e);
                    }
                }
                c::EFFECT_SET_BASE_DEFENSE => {
                    bdef = self.stat_value(e, card).max(0);
                    def = -1;
                }
                c::EFFECT_SWAP_DEFENSE_FINAL => {
                    def = self.stat_value(e, card);
                    up = 0;
                    upc = 0;
                }
                c::EFFECT_SET_BASE_ATTACK => batk = self.stat_value(e, card).max(0),
                c::EFFECT_SWAP_AD => swap_final = !swap_final,
                c::EFFECT_SWAP_BASE_AD => std::mem::swap(&mut batk, &mut bdef),
                _ => {}
            }
            self.cards[i].temp_stats[2] = bdef;
            let base = if def < 0 { bdef } else { def };
            let total = if rev {
                base.wrapping_sub(up).wrapping_sub(upc)
            } else {
                base.wrapping_add(up).wrapping_add(upc)
            };
            self.cards[i].temp_stats[3] = total.max(0);
        }
        for e in finals {
            self.cards[i].temp_stats[3] = self.stat_value(e, card);
        }
        if self.cards[i].temp_stats[1] == -1 {
            if swap_final {
                self.cards[i].temp_stats[3] = self.card_get_attack(card);
            }
            for e in finals_r {
                self.cards[i].temp_stats[3] = self.stat_value(e, card);
                if self.effects[e.0 as usize].flag[0] & FLAG_REPEAT != 0 {
                    self.cards[i].temp_stats[3] = self.stat_value(e, card);
                }
            }
        }
        let result = self.cards[i].temp_stats[3].max(0);
        self.cards[i].temp_stats[2] = -1;
        self.cards[i].temp_stats[3] = -1;
        result
    }
}
