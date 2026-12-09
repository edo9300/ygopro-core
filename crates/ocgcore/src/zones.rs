//! Free-zone counting. Upstream: `field::get_tofield_count`, `get_useable_count_other`,
//! `get_mzone_limit`, `get_szone_limit`, `get_forced_zones`, `filter_player_effect`.
//!
//! Not ported: the Extra Deck summoning rules (`get_useable_count_fromex`, the EMZ link checks),
//! which need a card being summoned; the `pcard` form of `get_forced_zones` is supported.

use crate::api::{Duel, Host};
use crate::ids::{CardId, EffectId};
use crate::script::lua::Param;
use crate::types::constants as c;

const FLAG_COUNT_LIMIT: u32 = 0x4;
const FLAG_ABSOLUTE_TARGET: u32 = 0x40;
const FLAG_PLAYER_TARGET: u32 = 0x800;

/// Why a location is being counted. Upstream: `LOCATION_REASON`.
pub(crate) const LOCATION_REASON_TOFIELD: u32 = 1;
pub(crate) const LOCATION_REASON_CONTROL: u32 = 2;

impl<H: Host> Duel<H> {
    /// Upstream: `effect::is_target_player`.
    pub(crate) fn effect_is_target_player(&self, e: EffectId, player: u8) -> bool {
        let d = &self.effects[e.0 as usize];
        if d.flag[0] & FLAG_PLAYER_TARGET == 0 {
            return false;
        }
        let this = self.effect_handler_player(e);
        if d.flag[0] & FLAG_ABSOLUTE_TARGET != 0 {
            (d.s_range != 0 && player == 0) || (d.o_range != 0 && player == 1)
        } else {
            (d.s_range != 0 && this == player) || (d.o_range != 0 && this != player)
        }
    }

    /// Upstream: `field::filter_player_effect(player, code, eset, sort = true)`.
    pub(crate) fn filter_player_effect(&mut self, player: u8, code: u64) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.field.effects.aura.range(u32::try_from(code).unwrap_or(0)) {
            if self.effect_is_target_player(e, player) && self.effect_is_available(e) {
                out.push(e);
            }
        }
        out.sort_by_key(|e| self.effects[e.0 as usize].id);
        out
    }

    /// The smallest value among a player's limit effects, starting from `max`. Each effect's value
    /// function receives `(effect, player, uplayer, reason)`.
    fn smallest_limit(&mut self, player: u8, uplayer: u8, reason: u32, code: u64, mut max: i32) -> i32 {
        if uplayer >= 2 {
            return max;
        }
        for e in self.filter_player_effect(player, code) {
            let v = self.effect_get_value(e, None, &[i64::from(player), i64::from(uplayer), i64::from(reason)]) as i32;
            max = max.min(v);
        }
        max
    }

    /// Upstream: `field::get_mzone_limit`.
    pub(crate) fn mzone_limit(&mut self, player: u8, uplayer: u8, reason: u32) -> i32 {
        let p = &self.field.players[usize::from(player)];
        let mut used = (p.used_location & 0x1f).count_ones() as i32;
        let mut max = 5;
        if self.field.is_flag(c::DUEL_EMZONE) {
            max = 7;
            used += i32::from(p.mzone[5].is_some()) + i32::from(p.mzone[6].is_some());
        }
        let max = self.smallest_limit(player, uplayer, reason, c::EFFECT_MAX_MZONE, max);
        max - used
    }

    /// Upstream: `field::get_szone_limit`.
    pub(crate) fn szone_limit(&mut self, player: u8, uplayer: u8, reason: u32) -> i32 {
        let used = ((self.field.players[usize::from(player)].used_location >> 8) & 0x1f).count_ones() as i32;
        let max = self.smallest_limit(player, uplayer, reason, c::EFFECT_MAX_SZONE, 5);
        max - used
    }

    /// Upstream: `field::get_forced_zones`: a bit mask of the zones a card may be put into.
    pub(crate) fn forced_zones(&mut self, card: Option<CardId>, player: u8, location: u8, uplayer: u8, reason: u32) -> u32 {
        if u64::from(location) != c::LOCATION_MZONE {
            return 0xff;
        }
        let mut effects = if uplayer < 2 { self.filter_player_effect(uplayer, c::EFFECT_MUST_USE_MZONE) } else { Vec::new() };
        if let Some(card) = card {
            effects.extend(self.card_filter_effect(card, c::EFFECT_MUST_USE_MZONE as u32, false));
        }
        let mut res: u32 = 0xff7f_ff7f;
        let ints = [i64::from(player), i64::from(uplayer), i64::from(reason)];
        for e in effects {
            let d = &self.effects[e.0 as usize];
            if d.flag[0] & FLAG_COUNT_LIMIT != 0 && d.count_limit == 0 {
                continue;
            }
            let (operation, player_target) = (d.operation, d.flag[0] & FLAG_PLAYER_TARGET != 0);
            if operation != 0 && !self.check_effect_condition(operation, e, &ints) {
                continue;
            }
            let v = self.effect_get_value(e, if player_target { None } else { card }, &ints) as i32 as u32;
            res &= v;
        }
        if uplayer == player || uplayer > 1 {
            res & 0xff
        } else {
            (res >> 16) & 0xff
        }
    }

    /// `interpreter::check_condition(function, n)` with the effect followed by integers.
    fn check_effect_condition(&mut self, function: i32, effect: EffectId, ints: &[i64]) -> bool {
        let handle = self.effects[effect.0 as usize].lua.clone();
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let mut params = vec![Param::Object(&handle)];
            params.extend(ints.iter().map(|&v| Param::Int(v)));
            lua.call_condition(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        result
    }

    /// Upstream: `field::get_tofield_count` for the main and spell/trap zones. Returns the count
    /// and the occupied-zone mask (`list`).
    pub(crate) fn tofield_count(&mut self, card: Option<CardId>, player: u8, location: u8, uplayer: u8, reason: u32, zone: u32) -> (i32, u32) {
        let loc = u64::from(location);
        if loc != c::LOCATION_MZONE && loc != c::LOCATION_SZONE {
            return (0, 0);
        }
        let p = &self.field.players[usize::from(player)];
        let mut flag = p.disabled_location | p.used_location;
        if loc == c::LOCATION_MZONE {
            flag |= !self.forced_zones(card, player, location, uplayer, reason);
            flag = (flag | !zone) & 0x1f;
        } else {
            flag = ((flag >> 8) | !zone) & 0x1f;
        }
        let count = 5 - flag.count_ones() as i32;
        if loc == c::LOCATION_MZONE {
            flag |= (1 << 5) | (1 << 6);
        }
        (count, flag)
    }

    /// Upstream: `field::get_useable_count_other`: the zone count, capped by the limit effects.
    pub(crate) fn useable_count_other(&mut self, card: Option<CardId>, player: u8, location: u8, uplayer: u8, reason: u32, zone: u32) -> (i32, u32) {
        let (count, list) = self.tofield_count(card, player, location, uplayer, reason, zone);
        let limit = if u64::from(location) == c::LOCATION_MZONE { self.mzone_limit(player, uplayer, reason) } else { self.szone_limit(player, uplayer, reason) };
        (count.min(limit), list)
    }
}
