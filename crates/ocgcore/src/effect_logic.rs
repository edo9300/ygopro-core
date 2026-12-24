//! Effect availability, targeting and filtering. Upstream: `effect::is_available`,
//! `effect::is_target`, `card::is_affect_by_effect`, `card::filter_effect`.
//!
//! Not modelled yet: effect-target and Xyz-material effect sources in the filters, and overlay
//! targets (`get_real_handler`). The per-card immune-effect list is refreshed by
//! `card_refresh_disable_status`, as upstream.

use crate::api::Duel;
use crate::effects::EffectContainer;
use crate::ids::{CardId, EffectId};
use crate::script::lua::Param;
use crate::types::constants as c;

pub(crate) mod flag {
    pub const FIELD_ONLY: u32 = 0x0008;
    pub const IGNORE_RANGE: u32 = 0x0020;
    pub const ABSOLUTE_TARGET: u32 = 0x0040;
    pub const IGNORE_IMMUNE: u32 = 0x0080;
    pub const SET_AVAILABLE: u32 = 0x0100;
    pub const CANNOT_NEGATE: u32 = 0x0200;
    pub const CANNOT_DISABLE: u32 = 0x0400;
    pub const PLAYER_TARGET: u32 = 0x0800;
    pub const SINGLE_RANGE: u32 = 0x20000;
    pub const SPSUM_PARAM: u32 = 0x0010_0000;
    pub const OWNER_RELATE: u32 = 0x0100_0000;
    pub const IMMEDIATELY_APPLY: u32 = 0x8000_0000;
}
const STATUS_AVAILABLE: u16 = 1;
const PLAYER_NONE: u8 = 2;

fn t(x: u64) -> u16 {
    u16::try_from(x).expect("effect type bits fit u16")
}
fn st(x: u64) -> u32 {
    u32::try_from(x).expect("status bits fit u32")
}

impl EffectContainer {
    /// The effects stored under `code`, in container order. Upstream: `equal_range(code)`.
    #[must_use]
    #[inline(always)]
    pub fn range(&self, code: u32) -> Vec<EffectId> {
        if self.1 >> (code & 127) & 1 == 0 {
            return Vec::new();
        }
        self.range_slow(code)
    }

    /// Whether effects may be stored under `code` (no false negatives).
    #[inline(always)]
    pub(crate) fn may_have(&self, code: u32) -> bool {
        self.1 >> (code & 127) & 1 != 0
    }

    #[inline(never)]
    fn range_slow(&self, code: u32) -> Vec<EffectId> {
        self.slice(code).iter().map(|&(_, e)| e).collect()
    }

    /// The entries stored under `code` (the container is sorted by key): a binary search, no scan.
    #[must_use]
    #[inline]
    pub fn slice(&self, code: u32) -> &[(u32, EffectId)] {
        let v = &self.0[..];
        if self.1 >> (code & 127) & 1 == 0 {
            return &[];
        }
        if v.len() <= 8 {
            // the common case (a card or the field holds a few effects): one short scan beats two binary searches
            let Some(lo) = v.iter().position(|&(k, _)| k >= code) else {
                return &[];
            };
            let n = v[lo..].iter().take_while(|&&(k, _)| k == code).count();
            return &v[lo..lo + n];
        }
        let lo = v.partition_point(|&(k, _)| k < code);
        if lo == v.len() || v[lo].0 != code {
            return &[];
        }
        // equal keys are adjacent and few: walk them rather than binary searching the end
        let n = v[lo..].iter().take_while(|&&(k, _)| k == code).count();
        &v[lo..lo + n]
    }

    /// `slice(code)`, or every entry when `code == 0`, collected (callers mutate the duel while walking it).
    #[must_use]
    pub fn matching(&self, code: u32) -> Vec<EffectId> {
        if code == 0 {
            self.0.iter().map(|&(_, e)| e).collect()
        } else {
            self.range(code)
        }
    }
}

impl Duel {
    fn eflag(&self, e: EffectId, f: u32) -> bool {
        self.effects[e.0 as usize].flag[0] & f != 0
    }

    /// Upstream: `effect::is_can_be_forbidden`.
    pub(crate) fn effect_can_be_forbidden(&self, e: EffectId) -> bool {
        let d = &self.effects[e.0 as usize];
        let ctr = u64::from(d.code & 0xf_0000);
        if self.eflag(e, flag::CANNOT_DISABLE) && !self.eflag(e, flag::CANNOT_NEGATE) {
            return false;
        }
        !(u64::from(d.code) == c::EFFECT_CHANGE_CODE
            || ctr == c::EFFECT_COUNTER_PERMIT
            || ctr == c::EFFECT_COUNTER_LIMIT)
    }

    /// Upstream: `effect::get_real_handler`: the Xyz monster a chained effect belongs to, or the monster a material's
    /// `EFFECT_TYPE_XMATERIAL` effect is granted to.
    pub(crate) fn effect_get_real_handler(&self, e: EffectId) -> Option<CardId> {
        let d = &self.effects[e.0 as usize];
        if d.active_handler.is_some() {
            return d.active_handler;
        }
        if d.kind & t(c::EFFECT_TYPE_XMATERIAL) != 0 {
            let k = &self.cards[d.handler?.0 as usize];
            return k.overlay_target.or(k.pre_overlay_target);
        }
        None
    }

    /// Upstream: `effect::get_handler`.
    pub(crate) fn effect_get_handler(&self, e: EffectId) -> Option<CardId> {
        self.effect_get_real_handler(e)
            .or(self.effects[e.0 as usize].handler)
    }

    /// Upstream: `effect::get_owner`.
    pub(crate) fn effect_get_owner(&self, e: EffectId) -> Option<CardId> {
        self.effect_get_real_handler(e)
            .or(self.effects[e.0 as usize].owner)
    }

    /// Upstream: `effect::in_range(const chain&)`.
    pub(crate) fn effect_in_range_of_chain(&self, e: EffectId, triggering_location: u64) -> bool {
        let d = &self.effects[e.0 as usize];
        if d.kind & t(c::EFFECT_TYPE_XMATERIAL) != 0 {
            return d
                .handler
                .is_some_and(|h| self.cards[h.0 as usize].overlay_target.is_some());
        }
        u64::from(d.range) & triggering_location != 0
    }

    /// Upstream: `effect::get_client_mode`: how the client shows the effect in a select prompt.
    pub(crate) fn effect_get_client_mode(&self, e: EffectId) -> u8 {
        let d = &self.effects[e.0 as usize];
        let mode = if d.flag[0] & flag::FIELD_ONLY != 0 {
            c::EFFECT_CLIENT_MODE_RESOLVE
        } else if u64::from(d.kind) & c::EFFECT_TYPE_ACTIONS == 0 {
            c::EFFECT_CLIENT_MODE_RESET
        } else {
            c::EFFECT_CLIENT_MODE_NORMAL
        };
        mode as u8
    }

    /// Upstream: `effect::get_handler_player`.
    pub(crate) fn effect_handler_player(&self, e: EffectId) -> u8 {
        let d = &self.effects[e.0 as usize];
        if d.flag[0] & flag::FIELD_ONLY != 0 {
            return d.effect_owner;
        }
        self.effect_get_handler(e)
            .and_then(|h| self.cards[h.0 as usize].controller)
            .map_or(PLAYER_NONE, |p| p.id())
    }

    /// Upstream: `effect::is_in_range_of_symbolic_mzone`.
    fn effect_in_symbolic_range(&self, e: EffectId, card: CardId) -> bool {
        let range = self.effects[e.0 as usize].range;
        if u64::from(range) & (c::LOCATION_MMZONE | c::LOCATION_EMZONE) == 0 {
            return true;
        }
        let card = &self.cards[card.0 as usize];
        !card.is_location(t(c::LOCATION_MZONE)) || card.is_location(range)
    }

    fn effect_in_range(&self, e: EffectId, card: CardId) -> bool {
        let overlay = self.effects[e.0 as usize]
            .handler
            .is_some_and(|h| self.cards[h.0 as usize].overlay_target.is_some());
        crate::effects::in_range(
            &self.effects[e.0 as usize],
            &self.cards[card.0 as usize],
            overlay,
        )
    }

    /// Upstream: `interpreter::check_condition(function, n)` with `(effect, card?)` parameters.
    fn check_function(&mut self, function: i32, effect: EffectId, card: Option<CardId>) -> bool {
        if function == 0 {
            return true;
        }
        let effect_handle = self.effects[effect.0 as usize].lua.clone();
        let card_handle = card.map(|c| self.cards[c.0 as usize].lua.clone());
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let mut params = vec![Param::Object(&effect_handle)];
            if let Some(h) = &card_handle {
                params.push(Param::Object(h));
            }
            lua.call_condition(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        result
    }

    /// Upstream: `effect::is_available`.
    pub(crate) fn effect_is_available(&mut self, e: EffectId) -> bool {
        let d = &self.effects[e.0 as usize];
        let (kind, code64) = (d.kind, u64::from(d.code));
        if kind & t(c::EFFECT_TYPE_ACTIONS) != 0 {
            return false;
        }
        let Some(handler) = self.effect_get_handler(e) else {
            return false;
        };
        // an effect made without an owner (upstream's `new_effect` leaves it null: the `AttackDisable` marker) is never its handler's own
        let owner = self.effect_get_owner(e);
        let hc = &self.cards[handler.0 as usize];
        let owner_status = owner.map(|o| u64::from(self.cards[o.0 as usize].status));
        let faceup = |card: &crate::card::Card| card.position & st(c::POS_FACEUP) != 0;
        let has = |card: &crate::card::Card, s: u64| card.status & st(s) != 0;
        let owner_has = |s: u64| owner_status.is_some_and(|os| os & s != 0);
        let forbidden = self.effect_can_be_forbidden(e);
        let (owner_relate, cannot_disable) = (
            self.eflag(e, flag::OWNER_RELATE),
            self.eflag(e, flag::CANNOT_DISABLE),
        );
        let own_handler = owner == Some(handler);
        // the owner-related checks shared by the three type groups
        let blocked = || {
            (owner_relate && forbidden && owner_has(c::STATUS_FORBIDDEN))
                || (own_handler && forbidden && has(hc, c::STATUS_FORBIDDEN))
                || (owner_relate && !cannot_disable && owner_has(c::STATUS_DISABLED))
                || (own_handler && !cannot_disable && has(hc, c::STATUS_DISABLED))
        };
        let (single_range, effect_enabled, immediately) = (
            self.eflag(e, flag::SINGLE_RANGE),
            has(hc, c::STATUS_EFFECT_ENABLED),
            self.eflag(e, flag::IMMEDIATELY_APPLY),
        );
        if kind & (t(c::EFFECT_TYPE_SINGLE) | t(c::EFFECT_TYPE_XMATERIAL)) != 0
            && kind & t(c::EFFECT_TYPE_FIELD) == 0
        {
            if hc.controller.is_none()
                && code64 != c::EFFECT_ADD_SETCODE
                && code64 != c::EFFECT_ADD_CODE
                && code64 != c::EFFECT_REVIVE_LIMIT
            {
                return false;
            }
            if !self.effect_in_symbolic_range(e, handler) {
                return false;
            }
            if single_range && !self.effect_in_range(e, handler) {
                return false;
            }
            if single_range && !effect_enabled && !immediately {
                return false;
            }
            if single_range && u64::from(hc.location) & c::LOCATION_ONFIELD != 0 && !faceup(hc) {
                return false;
            }
            if blocked() {
                return false;
            }
        }
        if kind & t(c::EFFECT_TYPE_EQUIP) != 0 {
            if hc.controller.is_none() || blocked() {
                return false;
            }
            if !self.eflag(e, 0x0100) && (!effect_enabled || !faceup(hc)) {
                return false;
            }
        }
        if kind & (t(c::EFFECT_TYPE_FIELD) | t(c::EFFECT_TYPE_TARGET)) != 0
            && !self.eflag(e, flag::FIELD_ONLY)
        {
            if hc.controller.is_none() {
                return false;
            }
            if !self.effect_in_symbolic_range(e, handler) || !self.effect_in_range(e, handler) {
                return false;
            }
            if !effect_enabled && !immediately {
                return false;
            }
            if u64::from(hc.location) & c::LOCATION_ONFIELD != 0 && !faceup(hc) {
                return false;
            }
            if blocked() || has(hc, c::STATUS_BATTLE_DESTROYED) {
                return false;
            }
        }
        let condition = self.effects[e.0 as usize].condition;
        if condition == 0 {
            return true;
        }
        let res = self.check_function(condition, e, None);
        let was = self.effects[e.0 as usize].status & STATUS_AVAILABLE != 0;
        if res {
            if !was {
                let id = self.field.next_field_id();
                self.effects[e.0 as usize].id = id;
            }
            self.effects[e.0 as usize].status |= STATUS_AVAILABLE;
        } else {
            self.effects[e.0 as usize].status &= !STATUS_AVAILABLE;
        }
        res
    }

    /// Upstream: `effect::is_target(card*)` for a card (never null here).
    pub(crate) fn effect_is_target(&mut self, e: EffectId, card: CardId) -> bool {
        let kind = self.effects[e.0 as usize].kind;
        if kind & t(c::EFFECT_TYPE_ACTIONS) != 0 {
            return false;
        }
        if kind & (t(c::EFFECT_TYPE_SINGLE) | t(c::EFFECT_TYPE_EQUIP) | t(c::EFFECT_TYPE_XMATERIAL))
            != 0
            && kind & t(c::EFFECT_TYPE_FIELD) == 0
        {
            return true;
        }
        if kind & t(c::EFFECT_TYPE_TARGET) != 0 && kind & t(c::EFFECT_TYPE_FIELD) == 0 {
            return self.effect_is_fit_target_function(e, card);
        }
        let pc = &self.cards[card.0 as usize];
        if !self.eflag(e, flag::SET_AVAILABLE)
            && u64::from(pc.location) & c::LOCATION_ONFIELD != 0
            && pc.position & st(c::POS_FACEUP) == 0
        {
            return false;
        }
        if !self.eflag(e, flag::IGNORE_RANGE) {
            let hidden = c::STATUS_SUMMONING
                | c::STATUS_SUMMON_DISABLED
                | c::STATUS_ACTIVATE_DISABLED
                | c::STATUS_SPSUMMON_STEP;
            if pc.status & st(hidden) != 0 || self.eflag(e, flag::SPSUM_PARAM) {
                return false;
            }
            let d = &self.effects[e.0 as usize];
            let controller = pc.controller.map_or(PLAYER_NONE, |p| p.id());
            let range = if self.eflag(e, flag::ABSOLUTE_TARGET) {
                if controller == 0 {
                    d.s_range
                } else {
                    d.o_range
                }
            } else if controller == self.effect_handler_player(e) {
                d.s_range
            } else {
                d.o_range
            };
            if !pc.is_location(range) {
                return false;
            }
        }
        self.effect_is_fit_target_function(e, card)
    }

    /// Upstream: `effect::is_fit_target_function(card*)`: the target function (when there is one) accepts `card`.
    pub(crate) fn effect_is_fit_target_function(&mut self, e: EffectId, card: CardId) -> bool {
        let tf = self.effects[e.0 as usize].target;
        self.check_function(tf, e, Some(card))
    }

    /// Upstream: `effect::get_label_object`: the card, effect, group or table `Effect.SetLabelObject` stored.
    pub(crate) fn effect_get_label_object(
        &mut self,
        e: EffectId,
    ) -> Option<crate::script::lua::ObjRef> {
        let label = self.effects[e.0 as usize].label_object;
        self.with_lua(|l| l.ref_object(label))
    }

    /// Upstream: `field::filter_inrange_cards`: the cards in the effect's `s_range` (own side) and `o_range` (other side)
    /// for which its target function holds, in `cardid` order (upstream's `card_set`).
    pub(crate) fn filter_inrange_cards(&mut self, e: EffectId) -> Vec<CardId> {
        if self.eflag(e, flag::PLAYER_TARGET | flag::SPSUM_PARAM) {
            return Vec::new();
        }
        let mut me = self.effect_handler_player(e);
        if me == PLAYER_NONE {
            return Vec::new();
        }
        let mut range = u64::from(self.effects[e.0 as usize].s_range);
        let mut cands: Vec<CardId> = Vec::new();
        for _ in 0..2 {
            let p = &self.field.players[usize::from(me)];
            if range & c::LOCATION_MZONE != 0 {
                cands.extend(p.mzone.iter().flatten().copied());
            }
            if range & c::LOCATION_SZONE != 0 {
                cands.extend(p.szone.iter().flatten().copied());
            }
            if range & c::LOCATION_GRAVE != 0 {
                cands.extend(p.grave.iter().copied());
            }
            if range & c::LOCATION_REMOVED != 0 {
                cands.extend(p.removed.iter().copied());
            }
            if range & c::LOCATION_HAND != 0 {
                cands.extend(p.hand.iter().copied());
            }
            if range & c::LOCATION_DECK != 0 {
                cands.extend(p.main.iter().copied());
            }
            if range & c::LOCATION_EXTRA != 0 {
                cands.extend(p.extra.iter().copied());
            }
            range = u64::from(self.effects[e.0 as usize].o_range);
            me = 1 - me;
        }
        let mut out = Vec::new();
        for id in cands {
            if self.effect_is_fit_target_function(e, id) {
                out.push(id);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Upstream: `card::is_affect_by_effect`.
    pub(crate) fn card_is_affected_by(&mut self, card: CardId, effect: Option<EffectId>) -> bool {
        let summoning = self.cards[card.0 as usize].status & st(c::STATUS_SUMMONING) != 0;
        if let Some(e) = effect {
            let code = u64::from(self.effects[e.0 as usize].code);
            if summoning
                && code != c::EFFECT_CANNOT_DISABLE_SUMMON
                && code != c::EFFECT_CANNOT_DISABLE_SPSUMMON
            {
                return false;
            }
            if self.eflag(e, flag::IGNORE_IMMUNE) {
                return true;
            }
            if self.effect_is_immuned(e, card) {
                return false;
            }
        }
        true
    }

    /// Upstream: `card::is_affected_by_effect(code)`: the first available effect with that code
    /// that applies to the card (single effects, equip, target and Xyz-material sources, then the field's aura effects).
    pub(crate) fn card_is_affected_by_effect(
        &mut self,
        card: CardId,
        code: u32,
    ) -> Option<EffectId> {
        if !self.card_may_have_effect(card, code) {
            return None;
        }
        for e in self.cards[card.0 as usize].effects.single.range(code) {
            if self.effect_is_available(e)
                && (!self.eflag(e, flag::SINGLE_RANGE) || self.card_is_affected_by(card, Some(e)))
            {
                return Some(e);
            }
        }
        for e in self.equip_source_effects(card, code) {
            if self.effect_is_available(e) && self.card_is_affected_by(card, Some(e)) {
                return Some(e);
            }
        }
        if let Some(&e) = self.target_and_material_effects(card, code, false).first() {
            return Some(e);
        }
        for e in self.field.effects.aura.range(code) {
            if !self.eflag(e, flag::PLAYER_TARGET)
                && self.effect_is_target(e, card)
                && self.effect_is_available(e)
                && self.card_is_affected_by(card, Some(e))
            {
                return Some(e);
            }
        }
        None
    }

    /// The `EFFECT_TYPE_EQUIP` effects with `code` that the cards equipped to `card` give it
    /// (`card::equiping_cards` -> `equip_effect`).
    #[inline]
    pub(crate) fn equip_source_effects(&self, card: CardId, code: u32) -> Vec<EffectId> {
        if self.cards[card.0 as usize].equiping_cards.is_empty() {
            return Vec::new();
        }
        self.cards[card.0 as usize]
            .equiping_cards
            .iter()
            .flat_map(|&q| self.cards[q.0 as usize].effects.equip.range(code))
            .collect()
    }

    /// The effects the cards that target `card` (`effect_target_owner` -> `target_effect`) and its Xyz materials
    /// (`xyz_materials` -> `xmaterial_effect`, the single kind) give it, as `card::filter_effect` / `get_card_effect`
    /// collect them: available, affecting the card, and (target effects) targeting it. `get_card_effect` looks the target
    /// effects up with `equal_range(code)` even for code 0 and the material effects with the code-0 wildcard.
    #[inline]
    fn target_and_material_effects(
        &mut self,
        card: CardId,
        code: u32,
        any_code_for_materials: bool,
    ) -> Vec<EffectId> {
        if self.cards[card.0 as usize].target_owner.is_empty()
            && self.cards[card.0 as usize].xyz_materials.is_empty()
        {
            return Vec::new();
        }
        self.target_and_material_effects_slow(card, code, any_code_for_materials)
    }

    #[inline(never)]
    fn target_and_material_effects_slow(
        &mut self,
        card: CardId,
        code: u32,
        any_code_for_materials: bool,
    ) -> Vec<EffectId> {
        let mut out = Vec::new();
        for owner in self.cards[card.0 as usize].target_owner.clone() {
            for e in self.cards[owner.0 as usize].effects.target.range(code) {
                if self.effect_is_available(e)
                    && self.effect_is_target(e, card)
                    && self.card_is_affected_by(card, Some(e))
                {
                    out.push(e);
                }
            }
        }
        for m in self.cards[card.0 as usize].xyz_materials.clone() {
            let list = if any_code_for_materials {
                self.cards[m.0 as usize].effects.xmaterial.matching(code)
            } else {
                self.cards[m.0 as usize].effects.xmaterial.range(code)
            };
            for e in list {
                if self.effects[e.0 as usize].kind & t(c::EFFECT_TYPE_FIELD) == 0
                    && self.effect_is_available(e)
                    && self.card_is_affected_by(card, Some(e))
                {
                    out.push(e);
                }
            }
        }
        out
    }

    /// Upstream: `card::is_affected_by_effect(code, target)`: as [`Self::card_is_affected_by_effect`],
    /// but the effect's value must also be non-zero for `target` (equip sources are not modelled).
    pub(crate) fn card_is_affected_by_effect_for(
        &mut self,
        card: CardId,
        code: u32,
        target: CardId,
    ) -> Option<EffectId> {
        for e in self.cards[card.0 as usize].effects.single.range(code) {
            if self.effect_is_available(e)
                && (!self.eflag(e, flag::SINGLE_RANGE) || self.card_is_affected_by(card, Some(e)))
                && self.effect_get_value(e, Some(target), &[]) != 0
            {
                return Some(e);
            }
        }
        for e in self.equip_source_effects(card, code) {
            if self.effect_is_available(e)
                && self.card_is_affected_by(card, Some(e))
                && self.effect_get_value(e, Some(target), &[]) != 0
            {
                return Some(e);
            }
        }
        for e in self.target_and_material_effects(card, code, false) {
            if self.effect_get_value(e, Some(target), &[]) != 0 {
                return Some(e);
            }
        }
        for e in self.field.effects.aura.range(code) {
            if !self.eflag(e, flag::PLAYER_TARGET)
                && self.effect_is_available(e)
                && self.effect_is_target(e, card)
                && self.card_is_affected_by(card, Some(e))
                && self.effect_get_value(e, Some(target), &[]) != 0
            {
                return Some(e);
            }
        }
        None
    }

    /// Upstream: `card::get_card_effect(code)` (`code` 0 means every code): the card's single and
    /// field effects, the equip, target and Xyz-material sources, then the field's aura effects that apply to it.
    pub(crate) fn card_get_card_effect(&mut self, card: CardId, code: u32) -> Vec<EffectId> {
        let mut out = Vec::new();
        let singles: Vec<EffectId> = self.cards[card.0 as usize].effects.single.matching(code);
        for e in singles {
            if self.effect_is_available(e)
                && (!self.eflag(e, flag::SINGLE_RANGE) || self.card_is_affected_by(card, Some(e)))
            {
                out.push(e);
            }
        }
        let fields: Vec<EffectId> = self.cards[card.0 as usize].effects.field.matching(code);
        for e in fields {
            if self.card_is_affected_by(card, Some(e)) {
                out.push(e);
            }
        }
        let equips: Vec<EffectId> = self.cards[card.0 as usize]
            .equiping_cards
            .iter()
            .flat_map(|&q| {
                self.cards[q.0 as usize]
                    .effects
                    .equip
                    .0
                    .iter()
                    .filter(|(k, _)| code == 0 || *k == code)
                    .map(|&(_, e)| e)
                    .collect::<Vec<_>>()
            })
            .collect();
        for e in equips {
            if self.effect_is_available(e) && self.card_is_affected_by(card, Some(e)) {
                out.push(e);
            }
        }
        out.extend(self.target_and_material_effects(card, code, true));
        let auras: Vec<EffectId> = self.field.effects.aura.matching(code);
        for e in auras {
            if !self.eflag(e, flag::PLAYER_TARGET)
                && self.effect_is_target(e, card)
                && self.effect_is_available(e)
                && self.card_is_affected_by(card, Some(e))
            {
                out.push(e);
            }
        }
        out
    }

    /// Upstream: `card::get_own_effects`: every effect registered on the card, by id.
    pub(crate) fn card_get_own_effects(&self, card: CardId) -> Vec<EffectId> {
        let ce = &self.cards[card.0 as usize].effects;
        let mut out: Vec<EffectId> = [&ce.single, &ce.field, &ce.equip, &ce.target, &ce.xmaterial]
            .iter()
            .flat_map(|c| c.0.iter().map(|&(_, e)| e))
            .collect();
        out.sort_by_key(|e| self.effects[e.0 as usize].id);
        out.dedup();
        out
    }

    /// Whether any place `card_filter_effect` and `card_is_affected_by_effect` look at may hold an effect with `code`. Most
    /// queries end here.
    #[inline]
    fn card_may_have_effect(&self, card: CardId, code: u32) -> bool {
        let k = &self.cards[card.0 as usize];
        k.effects.single.may_have(code)
            || self.field.effects.aura.may_have(code)
            || !k.equiping_cards.is_empty()
            || !k.target_owner.is_empty()
            || !k.xyz_materials.is_empty()
    }

    /// Upstream: `card::filter_effect(code, eset, sort)` over the single effects and the field's
    /// aura effects.
    #[inline]
    pub(crate) fn card_filter_effect(
        &mut self,
        card: CardId,
        code: u32,
        sort: bool,
    ) -> Vec<EffectId> {
        if !self.card_may_have_effect(card, code) {
            return Vec::new();
        }
        self.card_filter_effect_slow(card, code, sort)
    }

    #[inline(never)]
    fn card_filter_effect_slow(&mut self, card: CardId, code: u32, sort: bool) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.cards[card.0 as usize].effects.single.range(code) {
            if self.effect_is_available(e)
                && (!self.eflag(e, flag::SINGLE_RANGE) || self.card_is_affected_by(card, Some(e)))
            {
                out.push(e);
            }
        }
        for e in self.equip_source_effects(card, code) {
            if self.effect_is_available(e) && self.card_is_affected_by(card, Some(e)) {
                out.push(e);
            }
        }
        out.extend(self.target_and_material_effects(card, code, false));
        for e in self.field.effects.aura.range(code) {
            if !self.eflag(e, flag::PLAYER_TARGET)
                && self.effect_is_available(e)
                && self.effect_is_target(e, card)
                && self.card_is_affected_by(card, Some(e))
            {
                out.push(e);
            }
        }
        if sort {
            out.sort_by_key(|e| self.effects[e.0 as usize].id);
        }
        out
    }

    /// A run of `card::filter_effect(code, &eset, sort)` calls on one `effect_set`: a call with `sort` sorts the whole set
    /// collected so far (`std::sort(effect_sort_id)`), not only the effects it added.
    pub(crate) fn card_filter_effects(
        &mut self,
        card: CardId,
        calls: &[(u64, bool)],
    ) -> Vec<EffectId> {
        let mut out: Vec<EffectId> = Vec::new();
        for &(code, sort) in calls {
            out.extend(self.card_filter_effect(card, u32::try_from(code).unwrap(), false));
            if sort {
                out.sort_by_key(|e| self.effects[e.0 as usize].id);
            }
        }
        out
    }
}

impl crate::api::Duel {
    /// The cards a location query selects for `player` (then the opponent with `location2`).
    /// Upstream: `field::filter_field_card`. The pendulum zone is not tracked, so
    /// `LOCATION_PZONE` selects nothing.
    pub(crate) fn filter_field_card(
        &self,
        player: u8,
        location1: u16,
        location2: u16,
    ) -> Vec<crate::ids::CardId> {
        use crate::types::constants as c;
        if player > 1 {
            return Vec::new();
        }
        let three_columns = self.field.is_flag(c::DUEL_3_COLUMNS_FIELD);
        let mut out = Vec::new();
        let mut me = usize::from(player);
        for (round, loc) in [location1, location2].into_iter().enumerate() {
            let _ = round;
            let loc = u64::from(loc);
            let p = &self.field.players[me];
            let (m_lo, m_hi) = if three_columns { (1, 4) } else { (0, 5) };
            let hidden = c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP;
            if loc & c::LOCATION_MZONE != 0 {
                out.extend(
                    p.mzone
                        .iter()
                        .flatten()
                        .copied()
                        .filter(|id| u64::from(self.cards[id.0 as usize].status) & hidden == 0),
                );
            } else {
                if loc & c::LOCATION_MMZONE != 0 {
                    out.extend(p.mzone[m_lo..m_hi].iter().flatten().copied());
                }
                if loc & c::LOCATION_EMZONE != 0 {
                    out.extend(p.mzone[5..7].iter().flatten().copied());
                }
            }
            if loc & c::LOCATION_SZONE != 0 {
                out.extend(p.szone.iter().flatten().copied());
            } else {
                if loc & c::LOCATION_STZONE != 0 {
                    out.extend(p.szone[m_lo..m_hi].iter().flatten().copied());
                }
                if loc & c::LOCATION_FZONE != 0 {
                    out.extend(p.szone[5]);
                }
                if loc & c::LOCATION_PZONE != 0 {
                    for side in 0..2 {
                        out.extend(
                            p.szone[self.field.pzone_index(side)]
                                .filter(|id| self.cards[id.0 as usize].pzone),
                        );
                    }
                }
            }
            if loc & c::LOCATION_HAND != 0 {
                out.extend(p.hand.iter().copied());
            }
            if loc & c::LOCATION_DECK != 0 {
                out.extend(p.main.iter().copied());
            }
            if loc & c::LOCATION_EXTRA != 0 {
                out.extend(p.extra.iter().copied());
            }
            if loc & c::LOCATION_GRAVE != 0 {
                out.extend(p.grave.iter().copied());
            }
            if loc & c::LOCATION_REMOVED != 0 {
                out.extend(p.removed.iter().copied());
            }
            me = 1 - me;
        }
        out
    }
}

impl crate::api::Duel {
    /// The cards `Duel.GetMatchingGroup` and friends test, in upstream's iteration order and with
    /// its per-zone status filters. Upstream: the traversal of `field::filter_matching_card`.
    pub(crate) fn matching_candidates(
        &self,
        player: u8,
        location1: u16,
        location2: u16,
    ) -> Vec<crate::ids::CardId> {
        use crate::types::constants as c;
        if player > 1 {
            return Vec::new();
        }
        let three_columns = self.field.is_flag(c::DUEL_3_COLUMNS_FIELD);
        let st = |id: crate::ids::CardId| u64::from(self.cards[id.0 as usize].status);
        let mut out = Vec::new();
        let mut me = usize::from(player);
        for loc in [location1, location2] {
            let loc = u64::from(loc);
            let p = &self.field.players[me];
            let mz_ok = |id: &crate::ids::CardId| {
                st(*id)
                    & (c::STATUS_SUMMONING | c::STATUS_SUMMON_DISABLED | c::STATUS_SPSUMMON_STEP)
                    == 0
            };
            let sz_ok = |id: &crate::ids::CardId| st(*id) & c::STATUS_ACTIVATE_DISABLED == 0;
            let (lo, hi) = if three_columns { (1, 4) } else { (0, 5) };
            if loc & c::LOCATION_MZONE != 0 {
                out.extend(p.mzone.iter().flatten().copied().filter(mz_ok));
            } else {
                if loc & c::LOCATION_MMZONE != 0 {
                    out.extend(p.mzone[0..5].iter().flatten().copied().filter(mz_ok));
                }
                if loc & c::LOCATION_EMZONE != 0 {
                    let (elo, ehi) = if three_columns { (6, 6) } else { (5, 7) };
                    out.extend(p.mzone[elo..ehi].iter().flatten().copied().filter(mz_ok));
                }
            }
            if loc & c::LOCATION_SZONE != 0 {
                out.extend(p.szone.iter().flatten().copied().filter(sz_ok));
            } else {
                if loc & c::LOCATION_STZONE != 0 {
                    out.extend(p.szone[lo..hi].iter().flatten().copied().filter(sz_ok));
                }
                if loc & c::LOCATION_FZONE != 0 {
                    out.extend(p.szone[5].into_iter().filter(sz_ok));
                }
                if loc & c::LOCATION_PZONE != 0 {
                    for side in 0..2 {
                        out.extend(
                            p.szone[self.field.pzone_index(side)]
                                .into_iter()
                                .filter(|id| self.cards[id.0 as usize].pzone)
                                .filter(sz_ok),
                        );
                    }
                }
            }
            if loc & c::LOCATION_DECK != 0 {
                out.extend(p.main.iter().copied());
            }
            if loc & c::LOCATION_EXTRA != 0 {
                out.extend(p.extra.iter().copied());
            }
            if loc & c::LOCATION_HAND != 0 {
                out.extend(p.hand.iter().copied());
            }
            if loc & c::LOCATION_GRAVE != 0 {
                out.extend(p.grave.iter().copied());
            }
            if loc & c::LOCATION_REMOVED != 0 {
                out.extend(p.removed.iter().copied());
            }
            me = 1 - me;
        }
        out
    }

    /// The card at a location and sequence, with upstream's symbolic zones. Upstream:
    /// `field::get_field_card`.
    pub(crate) fn field_card_at(
        &self,
        player: u8,
        location: u16,
        sequence: u32,
    ) -> Option<crate::ids::CardId> {
        use crate::types::constants as c;
        let p = self.field.players.get(usize::from(player))?;
        let three = self.field.is_flag(c::DUEL_3_COLUMNS_FIELD);
        let seq = sequence as usize;
        let nth = |v: &[crate::ids::CardId]| v.get(seq).copied();
        match u64::from(location) {
            c::LOCATION_MZONE => p.mzone.get(seq).copied().flatten(),
            c::LOCATION_MMZONE if three => (seq < 3).then(|| p.mzone[seq + 1]).flatten(),
            c::LOCATION_MMZONE => (seq < 5).then(|| p.mzone[seq]).flatten(),
            c::LOCATION_EMZONE => (seq < 2).then(|| p.mzone[seq + 5]).flatten(),
            c::LOCATION_SZONE => p.szone.get(seq).copied().flatten(),
            c::LOCATION_STZONE if three => (seq < 3).then(|| p.szone[seq + 1]).flatten(),
            c::LOCATION_STZONE => (seq < 5).then(|| p.szone[seq]).flatten(),
            c::LOCATION_FZONE => (seq == 0).then(|| p.szone[5]).flatten(),
            c::LOCATION_PZONE => (seq < 2)
                .then(|| p.szone[self.field.pzone_index(sequence)])
                .flatten()
                .filter(|id| self.cards[id.0 as usize].pzone),
            c::LOCATION_DECK => nth(&p.main),
            c::LOCATION_HAND => nth(&p.hand),
            c::LOCATION_GRAVE => nth(&p.grave),
            c::LOCATION_REMOVED => nth(&p.removed),
            c::LOCATION_EXTRA => nth(&p.extra),
            _ => None,
        }
    }

    /// A player's main deck or extra deck, bottom first (upstream's `list_main` / `list_extra`).
    pub(crate) fn deck_list(&self, player: u8, extra: bool) -> Vec<crate::ids::CardId> {
        self.field
            .players
            .get(usize::from(player))
            .map_or_else(Vec::new, |p| {
                if extra {
                    p.extra.clone()
                } else {
                    p.main.clone()
                }
            })
    }
}

/// The disable / forbidden / immune bookkeeping. Upstream: `card::refresh_disable_status`,
/// `card::filter_immune_effect`, `card::filter_disable_related_cards`, `effect::is_immuned`,
/// `field::{update,add_to,adjust}_disable_check_list`.
impl Duel {
    /// Upstream: `effect::is_disable_related`.
    pub(crate) fn effect_is_disable_related(&self, e: EffectId) -> bool {
        matches!(
            u64::from(self.effects[e.0 as usize].code),
            c::EFFECT_IMMUNE_EFFECT
                | c::EFFECT_DISABLE
                | c::EFFECT_CANNOT_DISABLE
                | c::EFFECT_FORBIDDEN
        )
    }

    /// Upstream: `effect::is_immuned(card)`: whether a cached immune effect of `card` protects it from `e`.
    pub(crate) fn effect_is_immuned(&mut self, e: EffectId, card: CardId) -> bool {
        for pe in self.cards[card.0 as usize].immune_effect.clone() {
            if self.effect_is_available(pe)
                && self.effects[pe.0 as usize].value != 0
                && self.effect_check_value_condition(
                    pe,
                    &[
                        crate::effects::CArg::Effect(Some(e)),
                        crate::effects::CArg::Card(card),
                    ],
                )
            {
                return true;
            }
        }
        false
    }

    /// Upstream: `card::filter_single_continuous_effect(code, eset, sort = TRUE)`: the card's own single effects,
    /// the equip effects of the cards equipped to it, the target effects aimed at it and the non-field Xyz-material
    /// effects of its materials, in effect-id order.
    pub(crate) fn card_filter_single_continuous_effect(
        &mut self,
        card: CardId,
        code: u32,
    ) -> Vec<EffectId> {
        let mut list = self.cards[card.0 as usize].effects.single.range(code);
        list.extend(self.equip_source_effects(card, code));
        for owner in self.cards[card.0 as usize].target_owner.clone() {
            for e in self.cards[owner.0 as usize].effects.target.range(code) {
                if self.effect_is_target(e, card) {
                    list.push(e);
                }
            }
        }
        for m in self.cards[card.0 as usize].xyz_materials.clone() {
            for e in self.cards[m.0 as usize].effects.xmaterial.range(code) {
                if self.effects[e.0 as usize].kind & t(c::EFFECT_TYPE_FIELD) == 0 {
                    list.push(e);
                }
            }
        }
        list.sort_by_key(|&e| self.effects[e.0 as usize].id);
        list
    }

    /// Upstream: `card::filter_immune_effect`: rebuilds the cached `EFFECT_IMMUNE_EFFECT` list.
    pub(crate) fn card_filter_immune_effect(&mut self, card: CardId) {
        let code = c::EFFECT_IMMUNE_EFFECT as u32;
        let mut list = self.cards[card.0 as usize].effects.single.range(code);
        list.extend(self.equip_source_effects(card, code));
        for owner in self.cards[card.0 as usize].target_owner.clone() {
            for e in self.cards[owner.0 as usize].effects.target.range(code) {
                if self.effect_is_target(e, card) {
                    list.push(e);
                }
            }
        }
        for m in self.cards[card.0 as usize].xyz_materials.clone() {
            for e in self.cards[m.0 as usize].effects.xmaterial.range(code) {
                if self.effects[e.0 as usize].kind & t(c::EFFECT_TYPE_FIELD) == 0 {
                    list.push(e);
                }
            }
        }
        for e in self.field.effects.aura.range(code) {
            if self.effect_is_target(e, card) {
                list.push(e);
            }
        }
        list.sort_by_key(|e| self.effects[e.0 as usize].id);
        self.cards[card.0 as usize].immune_effect = list;
    }

    /// Upstream: `card::refresh_disable_status`.
    pub(crate) fn card_refresh_disable_status(&mut self, card: CardId) {
        self.card_filter_immune_effect(card);
        let (forbidden, disabled) = (st(c::STATUS_FORBIDDEN), st(c::STATUS_DISABLED));
        let is_forbidden = self
            .card_is_affected_by_effect(card, c::EFFECT_FORBIDDEN as u32)
            .is_some();
        let is_disabled = self
            .card_is_affected_by_effect(card, c::EFFECT_CANNOT_DISABLE as u32)
            .is_none()
            && self
                .card_is_affected_by_effect(card, c::EFFECT_DISABLE as u32)
                .is_some();
        let k = &mut self.cards[card.0 as usize];
        if is_forbidden {
            k.status |= forbidden;
        } else {
            k.status &= !forbidden;
        }
        if is_disabled {
            k.status |= disabled;
        } else {
            k.status &= !disabled;
        }
    }

    /// Upstream: `field::add_to_disable_check_list`.
    pub(crate) fn add_to_disable_check_list(&mut self, card: CardId) {
        self.field.effects.disable_check_set.insert(card);
    }

    /// Upstream: `field::filter_affected_cards`: the cards a field effect's ranges select that it targets.
    pub(crate) fn filter_affected_cards(&mut self, e: EffectId) -> Vec<CardId> {
        let d = &self.effects[e.0 as usize];
        if d.kind & t(c::EFFECT_TYPE_ACTIONS) != 0
            || d.kind & t(c::EFFECT_TYPE_FIELD) == 0
            || self.eflag(e, flag::PLAYER_TARGET | flag::SPSUM_PARAM)
        {
            return Vec::new();
        }
        let (s_range, o_range) = (d.s_range, d.o_range);
        let me = self.effect_handler_player(e);
        if me == PLAYER_NONE {
            return Vec::new();
        }
        let mut out = Vec::new();
        for k in self.filter_field_card(me, s_range, o_range) {
            if self.effect_is_target(e, k) {
                out.push(k);
            }
        }
        out
    }

    /// Upstream: `field::update_disable_check_list(effect)`.
    pub(crate) fn update_disable_check_list(&mut self, e: EffectId) {
        for k in self.filter_affected_cards(e) {
            self.add_to_disable_check_list(k);
        }
    }

    /// Upstream: `card::filter_disable_related_cards`.
    pub(crate) fn card_filter_disable_related_cards(&mut self, card: CardId) {
        let k = &self.cards[card.0 as usize];
        let (target, targets, overlay) =
            (k.equiping_target, k.target_cards.clone(), k.overlay_target);
        let own = self.card_get_own_effects(card);
        for e in own {
            if !self.effect_is_disable_related(e) {
                continue;
            }
            let kind = self.effects[e.0 as usize].kind;
            if kind & t(c::EFFECT_TYPE_FIELD) != 0 {
                self.update_disable_check_list(e);
            } else if kind & t(c::EFFECT_TYPE_EQUIP) != 0 && target.is_some() {
                self.add_to_disable_check_list(target.unwrap());
            } else if kind & t(c::EFFECT_TYPE_TARGET) != 0 && !targets.is_empty() {
                for k in &targets {
                    self.add_to_disable_check_list(*k);
                }
            } else if kind & t(c::EFFECT_TYPE_XMATERIAL) != 0 && overlay.is_some() {
                self.add_to_disable_check_list(overlay.unwrap());
            }
        }
    }

    /// Upstream: `field::adjust_disable_check_list`.
    pub(crate) fn adjust_disable_check_list(&mut self) {
        let (to_enable, to_disable, disabled, forbidden, enabled) = (
            st(c::STATUS_TO_ENABLE),
            st(c::STATUS_TO_DISABLE),
            st(c::STATUS_DISABLED),
            st(c::STATUS_FORBIDDEN),
            st(c::STATUS_EFFECT_ENABLED),
        );
        // upstream iterates the live ordered set: cards inserted during the loop with a greater key are visited too
        let mut last: Option<CardId> = None;
        loop {
            let next = match last {
                None => self.field.effects.disable_check_set.iter().next().copied(),
                Some(l) => self
                    .field
                    .effects
                    .disable_check_set
                    .range((std::ops::Bound::Excluded(l), std::ops::Bound::Unbounded))
                    .next()
                    .copied(),
            };
            let Some(card) = next else { break };
            last = Some(card);
            if self.cards[card.0 as usize].status & (to_enable | to_disable) == 0 {
                let pre = self.cards[card.0 as usize].status & (disabled | forbidden);
                self.card_refresh_disable_status(card);
                let new = self.cards[card.0 as usize].status & (disabled | forbidden);
                if pre != new && self.cards[card.0 as usize].status & enabled != 0 {
                    self.card_filter_disable_related_cards(card);
                    self.cards[card.0 as usize].status |=
                        if pre != 0 { to_enable } else { to_disable };
                }
            }
            let status = self.cards[card.0 as usize].status;
            if status & disabled != 0 && status & to_disable != 0 && status & to_enable == 0 {
                self.card_reset(
                    card,
                    u32::try_from(c::RESET_DISABLE).unwrap(),
                    u32::try_from(c::RESET_EVENT).unwrap(),
                );
            }
            self.cards[card.0 as usize].status &= !(to_enable | to_disable);
        }
        self.field.effects.disable_check_set.clear();
    }
}
