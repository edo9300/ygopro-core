//! Free-zone counting. Upstream: `field::get_tofield_count`, `get_useable_count_other`,
//! `get_mzone_limit`, `get_szone_limit`, `get_forced_zones`, `filter_player_effect`.
//!
//! The Extra Deck summoning rules (`get_useable_count_fromex`, `get_spsummonable_count_fromex`,
//! the EMZ link checks) take the card being summoned; the `pcard` form of `get_forced_zones` is supported.

use crate::api::{Duel, Host};
use crate::ids::{CardId, EffectId};
use crate::processor::{Flow, RefreshLocStep, Unit};
use crate::script::lua::Param;
use crate::types::constants as c;
use crate::types::Player;

const FLAG_COUNT_LIMIT: u32 = 0x4;
const FLAG_ABSOLUTE_TARGET: u32 = 0x40;
const FLAG_PLAYER_TARGET: u32 = 0x800;
const FLAG_REPEAT: u32 = 0x20_0000;

/// Why a location is being counted. Upstream: `LOCATION_REASON`.
pub(crate) const LOCATION_REASON_TOFIELD: u32 = 1;
pub(crate) const LOCATION_REASON_CONTROL: u32 = 2;
pub(crate) const LOCATION_REASON_SUMMON: u32 = 0x10;
pub(crate) const LOCATION_REASON_SPSUMMON: u32 = 0x11;
pub(crate) const LOCATION_REASON_SET: u32 = 0x12;

impl Duel {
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
        for e in self
            .field
            .effects
            .aura
            .range(u32::try_from(code).unwrap_or(0))
        {
            if self.effect_is_target_player(e, player) && self.effect_is_available(e) {
                out.push(e);
            }
        }
        out.sort_by_key(|e| self.effects[e.0 as usize].id);
        out
    }

    /// Upstream: `field::is_player_affected_by_effect`: the first available aura effect of `code` that targets the player,
    /// in the order the effects were registered (not sorted by id like `filter_player_effect`).
    pub(crate) fn is_player_affected_by_effect(
        &mut self,
        player: u8,
        code: u64,
    ) -> Option<EffectId> {
        for e in self
            .field
            .effects
            .aura
            .range(u32::try_from(code).unwrap_or(0))
        {
            if self.effect_is_target_player(e, player) && self.effect_is_available(e) {
                return Some(e);
            }
        }
        None
    }

    /// The smallest value among a player's limit effects, starting from `max`. Each effect's value
    /// function receives `(effect, player, uplayer, reason)`.
    fn smallest_limit(
        &mut self,
        player: u8,
        uplayer: u8,
        reason: u32,
        code: u64,
        mut max: i32,
    ) -> i32 {
        if uplayer >= 2 {
            return max;
        }
        for e in self.filter_player_effect(player, code) {
            let v = self.effect_get_value(
                e,
                None,
                &[i64::from(player), i64::from(uplayer), i64::from(reason)],
            ) as i32;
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
        let used = ((self.field.players[usize::from(player)].used_location >> 8) & 0x1f)
            .count_ones() as i32;
        let max = self.smallest_limit(player, uplayer, reason, c::EFFECT_MAX_SZONE, 5);
        max - used
    }

    /// Upstream: `field::get_forced_zones`: a bit mask of the zones a card may be put into.
    pub(crate) fn forced_zones(
        &mut self,
        card: Option<CardId>,
        player: u8,
        location: u8,
        uplayer: u8,
        reason: u32,
    ) -> u32 {
        if u64::from(location) != c::LOCATION_MZONE {
            return 0xff;
        }
        let mut effects = if uplayer < 2 {
            self.filter_player_effect(uplayer, c::EFFECT_MUST_USE_MZONE)
        } else {
            Vec::new()
        };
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
            let v = self.effect_get_value(e, if player_target { None } else { card }, &ints) as i32
                as u32;
            res &= v;
        }
        if uplayer == player || uplayer > 1 {
            res & 0xff
        } else {
            (res >> 16) & 0xff
        }
    }

    /// Upstream: `field::filter_field_effect(code)`: the available aura effects of `code`, in id order.
    pub(crate) fn filter_field_effect(&mut self, code: u64) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self
            .field
            .effects
            .aura
            .range(u32::try_from(code).unwrap_or(0))
        {
            if self.effect_is_available(e) {
                out.push(e);
            }
        }
        out.sort_by_key(|e| self.effects[e.0 as usize].id);
        out
    }

    /// Upstream: `field::refresh_location_info_instant`: rebuilds both players' disabled-location bits from the effects as they
    /// stand (no zone is asked for) and reports a change with `MSG_FIELD_DISABLED`.
    pub(crate) fn refresh_location_info_instant(&mut self) {
        let before = (self.field.players[0].disabled_location & 0xffff)
            | (self.field.players[1].disabled_location << 16);
        self.field.players[0].disabled_location = 0;
        self.field.players[1].disabled_location = 0;
        for e in self.filter_field_effect(c::EFFECT_DISABLE_FIELD) {
            let value = self.effect_get_value(e, None, &[]) as i32 as u32;
            self.field.players[0].disabled_location |= value & 0xff7f;
            self.field.players[1].disabled_location |= (value >> 16) & 0xff7f;
        }
        for (code, shift, mask) in [
            (c::EFFECT_USE_EXTRA_MZONE, 16, 0x1fu32),
            (c::EFFECT_USE_EXTRA_SZONE, 8, 0x1f00u32),
        ] {
            for e in self.filter_field_effect(code) {
                let p = usize::from(self.effect_handler_player(e));
                let value = self.effect_get_value(e, None, &[]) as i32 as u32;
                if p < 2 {
                    self.field.players[p].disabled_location |= (value >> shift) & mask;
                }
            }
        }
        let d1 = self.field.players[1].disabled_location;
        self.field.players[0].disabled_location |= (((d1 >> 5) & 1) << 6) | (((d1 >> 6) & 1) << 5);
        let d0 = self.field.players[0].disabled_location;
        self.field.players[1].disabled_location |= (((d0 >> 5) & 1) << 6) | (((d0 >> 6) & 1) << 5);
        let after = self.field.players[0].disabled_location
            | (self.field.players[1].disabled_location << 16);
        if before != after {
            emit!(self, |w| {
                w.u8(c::MSG_FIELD_DISABLED as u8).u32(after);
            });
        }
    }

    /// Upstream: `field::process(Processors::RefreshLoc&)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn refresh_loc_unit(
        &mut self,
        previously_disabled: &mut u32,
        current: &mut Option<EffectId>,
        dis_count: &mut u8,
        disfield: &mut Vec<EffectId>,
        extra_mzone: &mut Vec<EffectId>,
        extra_szone: &mut Vec<EffectId>,
        state: RefreshLocStep,
    ) -> Flow {
        // `field::field_used_count`: the number of set bits
        let used = |mask: u32| mask.count_ones() as i32;
        match state {
            RefreshLocStep::Begin => {
                if self.field.is_flag(c::DUEL_3_COLUMNS_FIELD) {
                    self.field.players[0].used_location |= 0x1111;
                    self.field.players[1].used_location |= 0x1111;
                }
                *previously_disabled = (self.field.players[0].disabled_location & 0xffff)
                    | (self.field.players[1].disabled_location << 16);
                self.field.players[0].disabled_location = 0;
                self.field.players[1].disabled_location = 0;
                disfield.clear();
                extra_mzone.clear();
                extra_szone.clear();
                for e in self.filter_field_effect(c::EFFECT_DISABLE_FIELD) {
                    let value = self.effect_get_value(e, None, &[]) as i32 as u32;
                    if value != 0 && self.effects[e.0 as usize].flag[0] & FLAG_REPEAT == 0 {
                        self.field.players[0].disabled_location |= value & 0xff7f;
                        self.field.players[1].disabled_location |= (value >> 16) & 0xff7f;
                    } else {
                        disfield.push(e);
                    }
                }
                for (code, shift, mask, list) in [
                    (c::EFFECT_USE_EXTRA_MZONE, 16, 0x1fu32, &mut *extra_mzone),
                    (c::EFFECT_USE_EXTRA_SZONE, 8, 0x1f00u32, &mut *extra_szone),
                ] {
                    for e in self.filter_field_effect(code) {
                        let p = usize::from(self.effect_handler_player(e));
                        let value = self.effect_get_value(e, None, &[]) as i32 as u32;
                        if p < 2 {
                            self.field.players[p].disabled_location |= (value >> shift) & mask;
                        }
                        if used((value >> 16) & 0x1f) < (value & 0xffff) as i32 {
                            list.push(e);
                        }
                    }
                }
                Flow::Next
            }
            RefreshLocStep::Ask => {
                if disfield.is_empty() {
                    return Flow::goto(RefreshLocStep::Extra);
                }
                let e = disfield.remove(0);
                *current = Some(e);
                if self.effects[e.0 as usize].operation == 0 {
                    self.effects[e.0 as usize].value = 0x80;
                    return Flow::goto(RefreshLocStep::Ask);
                }
                self.events
                    .sub_solving_event
                    .push(self.core.triggers.nil_event.clone());
                let player = self.effect_handler_player(e);
                self.proc
                    .emplace(Unit::ExecuteOperation { effect: e, player });
                Flow::Next
            }
            RefreshLocStep::Take => {
                let mut disabled = self.returns_i32() as u32 & 0xff7f_ff7f;
                if disabled == 0 {
                    disabled = 0x80;
                }
                let e = current.expect("a disable-field effect is being asked");
                if self.effect_handler_player(e) == 0 {
                    self.effects[e.0 as usize].value = disabled as i32;
                    self.field.players[0].disabled_location |= disabled & 0xff7f;
                    self.field.players[1].disabled_location |= (disabled >> 16) & 0xff7f;
                } else {
                    self.effects[e.0 as usize].value = ((disabled << 16) | (disabled >> 16)) as i32;
                    self.field.players[1].disabled_location |= disabled & 0xff7f;
                    self.field.players[0].disabled_location |= (disabled >> 16) & 0xff7f;
                }
                self.set_returns_i32(disabled as i32);
                Flow::goto(RefreshLocStep::Ask)
            }
            RefreshLocStep::Extra => {
                if extra_mzone.is_empty() {
                    return Flow::goto(RefreshLocStep::Spell);
                }
                let e = extra_mzone.remove(0);
                *current = Some(e);
                let p = self.effect_handler_player(e);
                let pf = &self.field.players[usize::from(p)];
                let mzone_flag = (pf.disabled_location | pf.used_location) & 0x1f;
                if mzone_flag == 0x1f {
                    return Flow::goto(RefreshLocStep::Spell);
                }
                let val = self.effect_get_value(e, None, &[]) as i32;
                let mut count = (val & 0xffff) - used(((val >> 16) & 0x1f) as u32);
                let empty = 5 - used(mzone_flag);
                let flag = mzone_flag | 0xffff_ffe0;
                if count > empty {
                    count = empty;
                }
                *dis_count = count as u8;
                self.proc.emplace(Unit::SelectPlace {
                    player: Player::from_id(p).expect("a handler player is 0 or 1"),
                    flag,
                    count: *dis_count,
                    disable_field: true,
                });
                Flow::Next
            }
            RefreshLocStep::TakeExtra => {
                let mut mzone_flag = 0u32;
                for i in 0..usize::from(*dis_count) {
                    mzone_flag |= 1u32 << self.returns_byte(i * 3 + 2);
                }
                let e = current.expect("an extra-zone effect is being asked");
                let p = usize::from(self.effect_handler_player(e));
                self.field.players[p].disabled_location |= mzone_flag;
                let d = &mut self.effects[e.0 as usize];
                d.value = (d.value as u32 | (mzone_flag << 16)) as i32;
                Flow::goto(RefreshLocStep::Extra)
            }
            RefreshLocStep::Spell => {
                if extra_szone.is_empty() {
                    return Flow::goto(RefreshLocStep::Finish);
                }
                let e = extra_szone.remove(0);
                *current = Some(e);
                let p = self.effect_handler_player(e);
                let pf = &self.field.players[usize::from(p)];
                let szone_flag = ((pf.disabled_location | pf.used_location) >> 8) & 0x1f;
                if szone_flag == 0x1f {
                    return Flow::goto(RefreshLocStep::Finish);
                }
                let val = self.effect_get_value(e, None, &[]) as i32;
                let mut count = ((val & 0xffff) - used(((val >> 16) & 0x1f) as u32)) as u32;
                let empty = (5 - used(szone_flag)) as u32;
                let flag = (szone_flag << 8) | 0xffff_e0ff;
                if count > empty {
                    count = empty;
                }
                *dis_count = count as u8;
                self.proc.emplace(Unit::SelectPlace {
                    player: Player::from_id(p).expect("a handler player is 0 or 1"),
                    flag,
                    count: *dis_count,
                    disable_field: true,
                });
                Flow::Next
            }
            RefreshLocStep::TakeSpell => {
                let mut szone_flag = 0u32;
                for i in 0..usize::from(*dis_count) {
                    szone_flag |= 1u32 << self.returns_byte(i * 3 + 2);
                }
                let e = current.expect("an extra-zone effect is being asked");
                let p = usize::from(self.effect_handler_player(e));
                self.field.players[p].disabled_location |= szone_flag << 8;
                let d = &mut self.effects[e.0 as usize];
                d.value = (d.value as u32 | (szone_flag << 16)) as i32;
                Flow::goto(RefreshLocStep::Spell)
            }
            RefreshLocStep::Finish => {
                let d1 = self.field.players[1].disabled_location;
                self.field.players[0].disabled_location |=
                    (((d1 >> 5) & 1) << 6) | (((d1 >> 6) & 1) << 5);
                let d0 = self.field.players[0].disabled_location;
                self.field.players[1].disabled_location |=
                    (((d0 >> 5) & 1) << 6) | (((d0 >> 6) & 1) << 5);
                let dis = self.field.players[0].disabled_location
                    | (self.field.players[1].disabled_location << 16);
                if dis != *previously_disabled {
                    emit!(self, |w| {
                        w.u8(c::MSG_FIELD_DISABLED as u8).u32(dis);
                    });
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `MoveToField` step 1, the part for a card that has just arrived in the Monster Zone: every
    /// `EFFECT_MUST_USE_MZONE` effect whose forced zones contain the card's sequence spends one use.
    pub(crate) fn must_use_mzone_spend(
        &mut self,
        target: CardId,
        move_player: u8,
        location_reason: u32,
    ) {
        let controller = self.cards[target.0 as usize]
            .controller
            .map_or(0, |p| p.id());
        let sequence = self.cards[target.0 as usize].sequence;
        let mut effects = self.filter_player_effect(0, c::EFFECT_MUST_USE_MZONE);
        effects.extend(self.filter_player_effect(1, c::EFFECT_MUST_USE_MZONE));
        effects.extend(self.card_filter_effect(target, c::EFFECT_MUST_USE_MZONE as u32, false));
        let real_reason = if location_reason != 0
            && location_reason != LOCATION_REASON_SUMMON
            && location_reason != LOCATION_REASON_SPSUMMON
            && location_reason != LOCATION_REASON_SET
        {
            location_reason
        } else if location_reason == 0 {
            LOCATION_REASON_CONTROL
        } else {
            LOCATION_REASON_TOFIELD
        };
        let ints = [
            i64::from(controller),
            i64::from(move_player),
            i64::from(real_reason),
        ];
        for e in effects {
            let d = &self.effects[e.0 as usize];
            if d.flag[0] & FLAG_COUNT_LIMIT != 0 && d.count_limit == 0 {
                continue;
            }
            let (operation, player_target) = (d.operation, d.flag[0] & FLAG_PLAYER_TARGET != 0);
            if operation != 0 && !self.check_effect_condition(operation, e, &ints) {
                continue;
            }
            let mut value =
                self.effect_get_value(e, if player_target { None } else { Some(target) }, &ints)
                    as i32 as u32;
            if self.effect_handler_player(e) != controller {
                value >>= 16;
            }
            if value & (1u32 << sequence) != 0 {
                self.effect_dec_count(e, crate::chain::PLAYER_NONE);
            }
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
    pub(crate) fn tofield_count(
        &mut self,
        card: Option<CardId>,
        player: u8,
        location: u8,
        uplayer: u8,
        reason: u32,
        zone: u32,
    ) -> (i32, u32) {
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

    /// Upstream: `field::get_useable_count(to_check, player, LOCATION_MZONE, uplayer, TOFIELD, zone)`.
    pub(crate) fn release_useable_count(
        &mut self,
        to_check: Option<CardId>,
        player: u8,
        uplayer: u8,
        zone: u32,
    ) -> i32 {
        match to_check {
            Some(card) if u64::from(self.cards[card.0 as usize].location) == c::LOCATION_EXTRA => {
                self.useable_count_fromex(card, player, uplayer, zone).0
            }
            _ => {
                self.useable_count_other(
                    to_check,
                    player,
                    c::LOCATION_MZONE as u8,
                    uplayer,
                    LOCATION_REASON_TOFIELD,
                    zone,
                )
                .0
            }
        }
    }

    /// Upstream: `field::get_useable_count`: a card in the Extra Deck going to the Monster Zone follows the Extra
    /// Deck rules (`get_useable_count_fromex`), everything else `get_useable_count_other`.
    pub(crate) fn useable_count_card(
        &mut self,
        card: Option<CardId>,
        player: u8,
        location: u8,
        uplayer: u8,
        reason: u32,
        zone: u32,
    ) -> (i32, u32) {
        match card {
            Some(k)
                if u64::from(location) == c::LOCATION_MZONE
                    && u64::from(self.cards[k.0 as usize].location) == c::LOCATION_EXTRA =>
            {
                self.useable_count_fromex(k, player, uplayer, zone)
            }
            _ => self.useable_count_other(card, player, location, uplayer, reason, zone),
        }
    }

    /// Upstream: `field::get_useable_count_other`: the zone count, capped by the limit effects.
    pub(crate) fn useable_count_other(
        &mut self,
        card: Option<CardId>,
        player: u8,
        location: u8,
        uplayer: u8,
        reason: u32,
        zone: u32,
    ) -> (i32, u32) {
        let (count, list) = self.tofield_count(card, player, location, uplayer, reason, zone);
        let limit = if u64::from(location) == c::LOCATION_MZONE {
            self.mzone_limit(player, uplayer, reason)
        } else {
            self.szone_limit(player, uplayer, reason)
        };
        (count.min(limit), list)
    }

    /// Upstream: `field::get_rule_zone_fromex`.
    pub(crate) fn rule_zone_fromex(&mut self, player: u8, card: CardId) -> u32 {
        if !self.field.is_flag(c::DUEL_EMZONE) {
            return 0x1f;
        }
        let k = &self.cards[card.0 as usize];
        let extra_types = u64::from(self.field.extra_deck_types()) & !c::TYPE_LINK;
        if self.field.is_flag(c::DUEL_FSX_MMZONE)
            && u64::from(k.position) & c::POS_FACEDOWN != 0
            && u64::from(k.data.card_type) & extra_types != 0
        {
            return 0x7f;
        }
        self.field_linked_zone(usize::from(player), false, false) | (1 << 5) | (1 << 6)
    }

    /// Upstream: `field::check_extra_link`: would `card` be extra-linked in Extra Monster Zone `sequence`?
    pub(crate) fn check_extra_link(&mut self, player: u8, card: CardId, sequence: usize) -> bool {
        let pi = usize::from(player);
        if self.field.players[pi].mzone[sequence].is_some() {
            return false;
        }
        let saved = {
            let k = &self.cards[card.0 as usize];
            (k.controller, k.location, k.sequence, k.position)
        };
        self.field.players[pi].mzone[sequence] = Some(card);
        {
            let k = &mut self.cards[card.0 as usize];
            k.controller = crate::types::Player::from_id(player);
            k.location = c::LOCATION_MZONE as u8;
            k.sequence = sequence as u32;
            k.position = c::POS_FACEUP_ATTACK as u32;
        }
        let ret = self.card_is_extra_link_state(card);
        self.field.players[pi].mzone[sequence] = None;
        let k = &mut self.cards[card.0 as usize];
        (k.controller, k.location, k.sequence, k.position) = saved;
        ret
    }

    /// Upstream: `field::get_spsummonable_count_fromex_rule4`.
    pub(crate) fn spsummonable_count_fromex_rule4(
        &mut self,
        card: CardId,
        player: u8,
        uplayer: u8,
        zone: u32,
    ) -> (i32, u32) {
        let pi = usize::from(player);
        let pl = crate::types::Player::from_id(player).expect("player is 0 or 1");
        let mzone = c::LOCATION_MZONE as u8;
        let p = &self.field.players[pi];
        let mut flag = p.disabled_location | p.used_location;
        let (m5, m6) = (p.mzone[5].is_some(), p.mzone[6].is_some());
        flag |= !self.forced_zones(Some(card), player, mzone, uplayer, LOCATION_REASON_TOFIELD);
        if m5
            && self.field.is_location_useable(pl, mzone, 6)
            && self.check_extra_link(player, card, 6)
        {
            flag |= 1 << 5;
        } else if m6
            && self.field.is_location_useable(pl, mzone, 5)
            && self.check_extra_link(player, card, 5)
        {
            flag |= 1 << 6;
        } else if m5 || m6 {
            flag |= (1 << 5) | (1 << 6);
        } else {
            if !self.field.is_location_useable(pl, mzone, 5) {
                flag |= 1 << 5;
            }
            if !self.field.is_location_useable(pl, mzone, 6) {
                flag |= 1 << 6;
            }
        }
        let rule_zone = self.rule_zone_fromex(player, card);
        flag = flag | !zone | !rule_zone;
        let mut count = 5 - (flag & 0x1f).count_ones() as i32;
        if !flag & ((1 << 5) | (1 << 6)) != 0 {
            count += 1;
        }
        (count, flag & 0x7f)
    }

    /// Upstream: `field::get_useable_count_fromex_rule4`: the Extra Monster Zone count, capped by the Monster Zone limit effects.
    pub(crate) fn useable_count_fromex_rule4(
        &mut self,
        card: CardId,
        player: u8,
        uplayer: u8,
        zone: u32,
    ) -> (i32, u32) {
        let (count, list) = self.spsummonable_count_fromex_rule4(card, player, uplayer, zone);
        let limit = self.mzone_limit(player, uplayer, LOCATION_REASON_TOFIELD);
        (count.min(limit), list)
    }

    /// Upstream: `field::get_spsummonable_count_fromex`.
    pub(crate) fn spsummonable_count_fromex(
        &mut self,
        card: CardId,
        player: u8,
        uplayer: u8,
        zone: u32,
    ) -> (i32, u32) {
        if self.field.is_flag(c::DUEL_EMZONE) {
            self.spsummonable_count_fromex_rule4(card, player, uplayer, zone)
        } else {
            self.tofield_count(
                Some(card),
                player,
                c::LOCATION_MZONE as u8,
                uplayer,
                LOCATION_REASON_TOFIELD,
                zone,
            )
        }
    }

    /// Upstream: `field::get_useable_count_fromex`.
    pub(crate) fn useable_count_fromex(
        &mut self,
        card: CardId,
        player: u8,
        uplayer: u8,
        zone: u32,
    ) -> (i32, u32) {
        if self.field.is_flag(c::DUEL_EMZONE) {
            self.useable_count_fromex_rule4(card, player, uplayer, zone)
        } else {
            self.useable_count_other(
                Some(card),
                player,
                c::LOCATION_MZONE as u8,
                uplayer,
                LOCATION_REASON_TOFIELD,
                zone,
            )
        }
    }
}
