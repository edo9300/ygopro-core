//! Registering effects on cards and on the field. Upstream: `card::add_effect`,
//! `field::add_effect` (the parts that need no effect evaluation).
//!
//! Registrations that would need machinery that is not ported yet are refused with an error
//! instead of being half-handled: oath and count-limited effects (the field's oath and
//! rechargeable sets), client hints, copying, grants, and the effect codes that set global flags
//! or raise events on registration. Disable checks are not tracked (nothing can be disabled yet).

use crate::api::Duel;
use crate::card::Card;
use crate::ids::{CardId, EffectId};
use crate::script::effect::EffectData;
use crate::types::constants as c;

/// The script effects of a duel (`Vec<EffectData>`), with a generation counter bumped by every mutable access
/// (`DerefMut`: indexing for write, `push`, `iter_mut`, ...). `process` uses it to skip the support-gate scan while no effect
/// could have changed; reads never bump it. Anything the gate reads that does not live in the store (the handler's card type)
/// calls [`EffectStore::touch`].
///
/// Writes through `store[i]` and [`EffectStore::push`] also record *which* effect may have changed, so the gate re-judges only
/// those; every other mutable access counts as a change of the whole store.
#[derive(Debug, Default)]
pub struct EffectStore {
    v: Vec<crate::script::effect::EffectData>,
    generation: u64,
    dirty: Vec<usize>,
    all_dirty: bool,
}

/// Past this many recorded writes a full scan is as cheap as visiting them one by one.
const DIRTY_LIMIT: usize = 256;

impl EffectStore {
    /// Marks the store as possibly changed.
    #[inline]
    pub(crate) fn touch(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.all_dirty = true;
    }

    #[inline]
    fn mark(&mut self, i: usize) {
        self.generation = self.generation.wrapping_add(1);
        if self.all_dirty || self.dirty.last() == Some(&i) {
            return;
        }
        if self.dirty.len() == DIRTY_LIMIT {
            self.all_dirty = true;
        } else {
            self.dirty.push(i);
        }
    }

    /// An effect for writing, if it exists.
    #[inline]
    pub(crate) fn get_mut(&mut self, i: usize) -> Option<&mut crate::script::effect::EffectData> {
        if i < self.v.len() {
            self.mark(i);
        }
        self.v.get_mut(i)
    }

    /// Adds an effect.
    pub(crate) fn push(&mut self, e: crate::script::effect::EffectData) {
        self.mark(self.v.len());
        self.v.push(e);
    }

    /// The effects that may have changed since the last call, in ascending order without repeats, or `None` for all of them.
    pub(crate) fn take_dirty(&mut self) -> Option<Vec<usize>> {
        let mut dirty = std::mem::take(&mut self.dirty);
        if std::mem::take(&mut self.all_dirty) {
            return None;
        }
        dirty.sort_unstable();
        dirty.dedup();
        Some(dirty)
    }

    /// The current generation.
    #[inline]
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

impl std::ops::Deref for EffectStore {
    type Target = Vec<crate::script::effect::EffectData>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.v
    }
}

impl std::ops::DerefMut for EffectStore {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.touch();
        &mut self.v
    }
}

impl std::ops::Index<usize> for EffectStore {
    type Output = crate::script::effect::EffectData;
    #[inline]
    fn index(&self, i: usize) -> &Self::Output {
        &self.v[i]
    }
}

impl std::ops::IndexMut<usize> for EffectStore {
    #[inline]
    fn index_mut(&mut self, i: usize) -> &mut Self::Output {
        self.mark(i);
        &mut self.v[i]
    }
}

/// A multimap keyed by effect code, in insertion order within a key. Upstream: `effect_container`.
#[derive(Debug, Clone, Default)]
pub struct EffectContainer(
    pub Vec<(u32, EffectId)>,
    /** Bloom filter over the codes ever inserted (`1 << (code & 127)`); removals leave stale bits, so it is a superset. */
    pub(crate) u128,
);

impl PartialEq for EffectContainer {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for EffectContainer {}

impl EffectContainer {
    /// `multimap::emplace`: after the existing entries with the same key.
    pub fn emplace(&mut self, code: u32, id: EffectId) {
        let at = self.0.partition_point(|&(k, _)| k <= code);
        self.0.insert(at, (code, id));
        self.1 |= 1u128 << (code & 127);
    }

    /// Whether nothing is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The effects a card owns. Upstream: `card::single_effect`, `field_effect`, `equip_effect`,
/// `target_effect`, `xmaterial_effect`.
#[derive(Debug, Clone, Default)]
pub struct CardEffects {
    /// `EFFECT_TYPE_SINGLE`.
    pub single: EffectContainer,
    /// `EFFECT_TYPE_FIELD`.
    pub field: EffectContainer,
    /// `EFFECT_TYPE_EQUIP`.
    pub equip: EffectContainer,
    /// `EFFECT_TYPE_TARGET`.
    pub target: EffectContainer,
    /// `EFFECT_TYPE_XMATERIAL`.
    pub xmaterial: EffectContainer,
}

/// The effects active on the field. Upstream: `field_effect::{aura,ignition,...}_effect`.
#[derive(Debug, Clone, Default)]
pub struct FieldEffects {
    /// Effects without `EFFECT_TYPE_ACTIONS`.
    pub aura: EffectContainer,
    /// `EFFECT_TYPE_IGNITION`.
    pub ignition: EffectContainer,
    /// Field `EFFECT_TYPE_TRIGGER_O`.
    pub trigger_o: EffectContainer,
    /// Field `EFFECT_TYPE_TRIGGER_F`.
    pub trigger_f: EffectContainer,
    /// `EFFECT_TYPE_QUICK_O`.
    pub quick_o: EffectContainer,
    /// `EFFECT_TYPE_QUICK_F`.
    pub quick_f: EffectContainer,
    /// `EFFECT_TYPE_ACTIVATE`.
    pub activate: EffectContainer,
    /// `EFFECT_TYPE_CONTINUOUS`.
    pub continuous: EffectContainer,
    /// Oath effects with the effect that was resolving when they were registered.
    /// Upstream: `effects.oath`.
    pub oath: Vec<(EffectId, Option<EffectId>)>,
    /// Effects with a `RESET_PHASE` reset. Upstream: `effects.pheff`.
    pub pheff: Vec<EffectId>,
    /// Effects with a `RESET_CHAIN` reset. Upstream: `effects.cheff`.
    pub cheff: Vec<EffectId>,
    /// Effects with a count limit. Upstream: `effects.rechargeable`.
    pub rechargeable: Vec<EffectId>,
    /// Effects taken off their card, waiting to be freed. Upstream: `core.reseted_effects`.
    pub reseted: Vec<EffectId>,
    /// Cards whose disable status must be re-evaluated. Upstream: `effects.disable_check_set`.
    pub disable_check_set: std::collections::BTreeSet<CardId>,
    /// The `EFFECT_SPSUMMON_COUNT_LIMIT` effects among the aura effects. Upstream: `effects.spsummon_count_eff`.
    pub spsummon_count_eff: Vec<EffectId>,
    /// `EFFECT_TYPE_GRANT` effects with the effect each card gained from them. Upstream: `effects.grant_effect`.
    pub grant: Vec<(EffectId, Vec<(CardId, EffectId)>)>,
}

const FLAG_FUNC_VALUE: u32 = 0x0002;
const FLAG_COUNT_LIMIT: u32 = 0x0004;
const FLAG_COPY_INHERIT: u32 = 0x2000;
const FLAG_UNCOPYABLE: u32 = 0x0004_0000;
const FLAG_SINGLE_RANGE: u32 = 0x20000;
const FLAG_OATH: u32 = 0x0008_0000;
const FLAG_CLIENT_HINT: u32 = 0x0400_0000;
const FLAG_INITIAL: u32 = 0x0001;
pub(crate) const FLAG_FIELD_ONLY: u32 = 0x0008;
pub(crate) const FLAG_PLAYER_TARGET: u32 = 0x0800;
const FLAG_NO_TURN_RESET: u32 = 0x40_0000;

fn ty(x: u64) -> u16 {
    u16::try_from(x).expect("effect type bits fit u16")
}

/// Upstream: `effect::in_range(card*)`.
pub(crate) fn in_range(e: &EffectData, card: &Card, overlay_target: bool) -> bool {
    if e.kind & ty(c::EFFECT_TYPE_XMATERIAL) != 0 {
        return overlay_target;
    }
    let mut real = u64::from(e.range);
    if real & (c::LOCATION_MMZONE | c::LOCATION_EMZONE) != 0 {
        real &= !(c::LOCATION_MMZONE | c::LOCATION_EMZONE);
        real |= c::LOCATION_MZONE;
    }
    card.is_location(u16::try_from(real).expect("range fits u16"))
}

impl Duel {
    /// Upstream: `card::add_effect`. Returns the effect's id, or 0 when nothing was registered.
    ///
    /// # Errors
    /// A message for a registration this port cannot handle yet.
    pub(crate) fn card_add_effect(
        &mut self,
        card_id: CardId,
        effect_id: EffectId,
    ) -> Result<u32, String> {
        let (kind, code, flag) = {
            let e = &self.effects[effect_id.0 as usize];
            (e.kind, e.code, e.flag[0])
        };
        let card = &self.cards[card_id.0 as usize];
        let copying = u64::from(card.status) & c::STATUS_COPYING_EFFECT != 0;
        if copying && flag & FLAG_UNCOPYABLE != 0 {
            self.core.counts.uncopy.push(effect_id);
            return Ok(0);
        }
        let code64 = u64::from(code);
        if code64 == c::EFFECT_SELF_TOGRAVE {
            self.core.adjust.self_tograve_flag = true;
        }
        if code64 == c::EVENT_DETACH_MATERIAL {
            self.core.adjust.detach_event = true;
        }
        let single = kind & ty(c::EFFECT_TYPE_SINGLE) != 0;
        if single && flag & FLAG_SINGLE_RANGE == 0 {
            // A new stat-setting effect replaces the single effects it overrides.
            let overridden: &[u64] = match code64 {
                c::EFFECT_SET_ATTACK | c::EFFECT_SET_BASE_ATTACK => &[
                    c::EFFECT_SET_ATTACK,
                    c::EFFECT_SET_ATTACK_FINAL,
                    c::EFFECT_SET_BASE_ATTACK,
                ],
                c::EFFECT_SET_ATTACK_FINAL => &[
                    c::EFFECT_UPDATE_ATTACK,
                    c::EFFECT_SET_ATTACK,
                    c::EFFECT_SET_ATTACK_FINAL,
                ],
                c::EFFECT_SET_DEFENSE | c::EFFECT_SET_BASE_DEFENSE => &[
                    c::EFFECT_SET_DEFENSE,
                    c::EFFECT_SET_DEFENSE_FINAL,
                    c::EFFECT_SET_BASE_DEFENSE,
                ],
                c::EFFECT_SET_DEFENSE_FINAL => &[
                    c::EFFECT_UPDATE_DEFENSE,
                    c::EFFECT_SET_DEFENSE,
                    c::EFFECT_SET_DEFENSE_FINAL,
                ],
                _ => &[],
            };
            if !overridden.is_empty() {
                let doomed: Vec<EffectId> = self.cards[card_id.0 as usize]
                    .effects
                    .single
                    .0
                    .iter()
                    .map(|&(_, e)| e)
                    .filter(|e| {
                        let d = &self.effects[e.0 as usize];
                        overridden.contains(&u64::from(d.code))
                            && d.flag[0] & FLAG_SINGLE_RANGE == 0
                    })
                    .collect();
                for e in doomed {
                    self.card_remove_effect(card_id, e)?;
                }
            }
        }
        let field_type = kind & ty(c::EFFECT_TYPE_FIELD) != 0;
        let target = if single {
            0
        } else if kind & ty(c::EFFECT_TYPE_EQUIP) != 0 {
            1
        } else if kind & ty(c::EFFECT_TYPE_TARGET) != 0 {
            2
        } else if kind & ty(c::EFFECT_TYPE_XMATERIAL) != 0 {
            3
        } else if field_type {
            4
        } else {
            return Ok(0);
        };
        let id = self.field.next_field_id();
        let card_type = self.cards[card_id.0 as usize].data.card_type;
        let initializing =
            u64::from(self.cards[card_id.0 as usize].status) & c::STATUS_INITIALIZING != 0;
        let e = &mut self.effects[effect_id.0 as usize];
        e.id = id;
        e.initial_id = id;
        e.card_type = card_type;
        if initializing {
            e.flag[0] |= FLAG_INITIAL;
        }
        if copying {
            e.copy_id = self.infos.copy_id;
            e.reset_flag |= self.core.counts.copy_reset;
            e.reset_count = self.core.counts.copy_reset_count;
        }
        if e.flag[0] & FLAG_COPY_INHERIT != 0 {
            if let Some(re) = self.core.reason_effect {
                let (rcid, rflag, rcount) = {
                    let r = &self.effects[re.0 as usize];
                    (r.copy_id, r.reset_flag, r.reset_count)
                };
                if rcid != 0 {
                    let e = &mut self.effects[effect_id.0 as usize];
                    e.copy_id = rcid;
                    e.reset_flag |= rflag;
                    if e.reset_count > rcount {
                        e.reset_count = rcount;
                    }
                }
            }
        }
        let e = &mut self.effects[effect_id.0 as usize];
        e.handler = Some(card_id);
        let effects = &mut self.cards[card_id.0 as usize].effects;
        match target {
            0 => effects.single.emplace(code, effect_id),
            1 => effects.equip.emplace(code, effect_id),
            2 => effects.target.emplace(code, effect_id),
            3 => effects.xmaterial.emplace(code, effect_id),
            _ => effects.field.emplace(code, effect_id),
        }
        if field_type {
            let card = &self.cards[card_id.0 as usize];
            let e = &self.effects[effect_id.0 as usize];
            let hand_trigger = card.controller.is_some()
                && e.range & u16::try_from(c::LOCATION_HAND).unwrap() != 0
                && e.kind & ty(c::EFFECT_TYPE_TRIGGER_O) != 0
                && u64::from(e.code) & c::EVENT_PHASE == 0;
            if in_range(e, card, card.overlay_target.is_some()) || hand_trigger {
                self.field_add_effect(effect_id)?;
            }
        }
        if self.cards[card_id.0 as usize].controller.is_some()
            && self.effect_is_disable_related(effect_id)
        {
            let k = &self.cards[card_id.0 as usize];
            let check: Vec<CardId> = match target {
                1 => k.equiping_target.into_iter().collect(),
                2 => k.target_cards.clone(),
                3 => k.overlay_target.into_iter().collect(),
                _ => vec![card_id],
            };
            for t in check {
                self.add_to_disable_check_list(t);
            }
        }
        // Bookkeeping the phase-end and chain-end sweeps will use.
        const RESET_PHASE: u32 = 0x4000_0000;
        const RESET_CHAIN: u32 = 0x8000_0000;
        let e = &mut self.effects[effect_id.0 as usize];
        let (flag, reset_flag) = (e.flag[0], e.reset_flag);
        if reset_flag & RESET_PHASE != 0 && e.reset_count == 0 {
            e.reset_count += 1;
        }
        let reason = self.core.reason_effect;
        let fe = &mut self.field.effects;
        if flag & FLAG_OATH != 0 {
            fe.oath.push((effect_id, reason));
        }
        if reset_flag & RESET_PHASE != 0 && !fe.pheff.contains(&effect_id) {
            fe.pheff.push(effect_id);
        }
        if reset_flag & RESET_CHAIN != 0 && !fe.cheff.contains(&effect_id) {
            fe.cheff.push(effect_id);
        }
        if flag & FLAG_COUNT_LIMIT != 0 && !fe.rechargeable.contains(&effect_id) {
            fe.rechargeable.push(effect_id);
        }
        if flag & FLAG_CLIENT_HINT != 0 {
            let description = self.effects[effect_id.0 as usize].description;
            self.emit_card_hint(card_id, c::CHINT_DESC_ADD as u8, description);
        }
        if target == 0 && code64 == c::EFFECT_UPDATE_LEVEL && flag & FLAG_SINGLE_RANGE == 0 {
            let val = self.effect_get_value(effect_id, Some(card_id), &[]) as i32;
            if val > 0 {
                self.raise_single_event(
                    card_id,
                    None,
                    c::EVENT_LEVEL_UP as u32,
                    Some(effect_id),
                    0,
                    0,
                    0,
                    val as u32,
                );
                self.process_single_event();
            }
        }
        Ok(id)
    }

    /// Refreshes every overlay material's copy of its target's place.
    pub(crate) fn sync_overlay_locs(&mut self) {
        #[cfg(debug_assertions)]
        self.check_overlay_holders();
        // Materials are never holders of their own materials in a way that matters here, so a holder's list is stable while it is walked.
        for at in 0..self.overlay_holders.len() {
            let h = self.overlay_holders[at].0 as usize;
            let k = &self.cards[h];
            let info = (k.controller, k.location, k.sequence);
            for j in 0..self.cards[h].xyz_materials.len() {
                let m = self.cards[h].xyz_materials[j];
                self.cards[m.0 as usize].ov_loc = Some(info);
            }
        }
    }

    /// Debug check: `overlay_holders` is exactly the cards with materials, in card order.
    #[cfg(debug_assertions)]
    fn check_overlay_holders(&self) {
        let with = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, k)| !k.xyz_materials.is_empty())
            .map(|(i, _)| i);
        assert!(
            with.eq(self.overlay_holders.iter().map(|h| h.0 as usize)),
            "overlay_holders is out of step with the cards' materials"
        );
    }

    /// Upstream: `card::xyz_add`.
    pub(crate) fn card_xyz_add(&mut self, target: CardId, mat: CardId) {
        if self.cards[mat.0 as usize].location != 0 {
            return;
        }
        self.cards[target.0 as usize].xyz_materials.push(mat);
        if let Err(at) = self
            .overlay_holders
            .binary_search_by_key(&target.0, |h| h.0)
        {
            self.overlay_holders.insert(at, target);
        }
        let n = self.cards[target.0 as usize].xyz_materials.len() as u32 - 1;
        let k = &mut self.cards[mat.0 as usize];
        k.overlay_target = Some(target);
        k.pre_overlay_target = None;
        k.controller = None;
        k.location = c::LOCATION_OVERLAY as u8;
        k.sequence = n;
        self.sync_overlay_locs();
        for e in self.cards[mat.0 as usize]
            .effects
            .xmaterial
            .0
            .iter()
            .map(|&(_, e)| e)
            .collect::<Vec<_>>()
        {
            if self.effects[e.0 as usize].kind & ty(c::EFFECT_TYPE_FIELD) != 0 {
                self.field_add_effect(e)
                    .expect("an Xyz material's field effect registers");
            }
        }
    }

    /// Upstream: `card::xyz_remove`.
    pub(crate) fn card_xyz_remove(&mut self, target: CardId, mat: CardId) {
        if self.cards[mat.0 as usize].overlay_target != Some(target) {
            return;
        }
        let seq = self.cards[mat.0 as usize].sequence as usize;
        self.cards[target.0 as usize].xyz_materials.remove(seq);
        if self.cards[target.0 as usize].xyz_materials.is_empty() {
            self.overlay_holders.retain(|&h| h != target);
        }
        if !self.core.chains.current_chain.is_empty()
            && !self.core.chains.just_sent_cards.contains(&mat)
        {
            self.core.chains.just_sent_cards.push(mat);
        }
        let k = &mut self.cards[mat.0 as usize];
        k.previous.controller = k.controller;
        k.previous.location = k.location;
        k.previous.sequence = k.sequence;
        k.controller = None;
        k.location = 0;
        k.sequence = 0;
        k.pre_overlay_target = k.overlay_target.take();
        k.ov_loc = None;
        for (i, m) in self.cards[target.0 as usize]
            .xyz_materials
            .clone()
            .into_iter()
            .enumerate()
        {
            self.cards[m.0 as usize].sequence = i as u32;
        }
        for e in self.cards[mat.0 as usize]
            .effects
            .xmaterial
            .0
            .iter()
            .map(|&(_, e)| e)
            .collect::<Vec<_>>()
        {
            if self.effects[e.0 as usize].kind & ty(c::EFFECT_TYPE_FIELD) != 0 {
                self.field_remove_effect(e);
            }
        }
    }

    /// Upstream: `card::add_card_target`.
    pub(crate) fn card_add_card_target(&mut self, card: CardId, target: CardId) {
        let t = &mut self.cards[card.0 as usize].target_cards;
        if let Err(at) = t.binary_search(&target) {
            t.insert(at, target);
        }
        let o = &mut self.cards[target.0 as usize].target_owner;
        if let Err(at) = o.binary_search(&card) {
            o.insert(at, card);
        }
        self.disable_check_for_target_effects(card, target);
        let (a, b) = (
            self.cards[card.0 as usize].clone(),
            self.cards[target.0 as usize].clone(),
        );
        emit!(self, |w| {
            w.u8(c::MSG_CARD_TARGET as u8);
            a.write_info_location(w);
            b.write_info_location(w);
        });
    }

    /// The `target_effect` loop of `add_card_target` / `cancel_card_target` / `clear_card_target`:
    /// `target` joins the disable-check set when `owner` has a disable-related target effect.
    fn disable_check_for_target_effects(&mut self, owner: CardId, target: CardId) {
        let any = self.cards[owner.0 as usize]
            .effects
            .target
            .0
            .clone()
            .into_iter()
            .any(|(_, e)| self.effect_is_disable_related(e));
        if any {
            self.add_to_disable_check_list(target);
        }
    }

    /// Upstream: `card::cancel_card_target`.
    pub(crate) fn card_cancel_card_target(&mut self, card: CardId, target: CardId) {
        let t = &mut self.cards[card.0 as usize].target_cards;
        let Ok(at) = t.binary_search(&target) else {
            return;
        };
        t.remove(at);
        let o = &mut self.cards[target.0 as usize].target_owner;
        if let Ok(at) = o.binary_search(&card) {
            o.remove(at);
        }
        self.disable_check_for_target_effects(card, target);
        let (a, b) = (
            self.cards[card.0 as usize].clone(),
            self.cards[target.0 as usize].clone(),
        );
        emit!(self, |w| {
            w.u8(c::MSG_CANCEL_TARGET as u8);
            a.write_info_location(w);
            b.write_info_location(w);
        });
    }

    /// Upstream: `card::clear_card_target`.
    pub(crate) fn card_clear_card_target(&mut self, card: CardId) {
        let owners = std::mem::take(&mut self.cards[card.0 as usize].target_owner);
        for o in owners {
            self.cards[o.0 as usize].target_cards.retain(|&x| x != card);
            self.disable_check_for_target_effects(o, card);
        }
        let targets = std::mem::take(&mut self.cards[card.0 as usize].target_cards);
        for t in targets {
            self.cards[t.0 as usize].target_owner.retain(|&x| x != card);
            self.disable_check_for_target_effects(card, t);
            let doomed: Vec<EffectId> = self.cards[t.0 as usize]
                .effects
                .single
                .0
                .iter()
                .map(|&(_, e)| e)
                .filter(|&e| {
                    let d = &self.effects[e.0 as usize];
                    d.owner == Some(card)
                        && d.flag[0] & 0x0100_0000 /* EFFECT_FLAG_OWNER_RELATE */ != 0
                })
                .collect();
            for e in doomed {
                let _ = self.card_remove_effect(t, e);
            }
        }
    }

    /// Upstream: `card::remove_effect`. The disable-check bookkeeping is skipped: no admitted effect can
    /// disable anything.
    pub(crate) fn card_remove_effect(
        &mut self,
        card_id: CardId,
        effect_id: EffectId,
    ) -> Result<(), String> {
        let (kind, code, flag, reset_flag) = {
            let d = &self.effects[effect_id.0 as usize];
            (d.kind, u64::from(d.code), d.flag[0], d.reset_flag)
        };
        let fx = &mut self.cards[card_id.0 as usize].effects;
        let container = if kind & ty(c::EFFECT_TYPE_SINGLE) != 0 {
            &mut fx.single
        } else if kind & ty(c::EFFECT_TYPE_EQUIP) != 0 {
            &mut fx.equip
        } else if kind & ty(c::EFFECT_TYPE_TARGET) != 0 {
            &mut fx.target
        } else if kind & ty(c::EFFECT_TYPE_XMATERIAL) != 0 {
            &mut fx.xmaterial
        } else {
            &mut fx.field
        };
        let Some(at) = container.0.iter().position(|&(_, e)| e == effect_id) else {
            return Ok(());
        };
        let is_field = kind & ty(c::EFFECT_TYPE_FIELD) != 0
            && kind
                & ty(c::EFFECT_TYPE_SINGLE
                    | c::EFFECT_TYPE_EQUIP
                    | c::EFFECT_TYPE_TARGET
                    | c::EFFECT_TYPE_XMATERIAL)
                == 0;
        if is_field
            && self.effect_is_disable_related(effect_id)
            && self.effect_is_available(effect_id)
        {
            self.update_disable_check_list(effect_id);
        }
        let fx = &mut self.cards[card_id.0 as usize].effects;
        let container = if kind & ty(c::EFFECT_TYPE_SINGLE) != 0 {
            &mut fx.single
        } else if kind & ty(c::EFFECT_TYPE_EQUIP) != 0 {
            &mut fx.equip
        } else if kind & ty(c::EFFECT_TYPE_TARGET) != 0 {
            &mut fx.target
        } else if kind & ty(c::EFFECT_TYPE_XMATERIAL) != 0 {
            &mut fx.xmaterial
        } else {
            &mut fx.field
        };
        container.0.remove(at);
        if is_field && self.registers_on_field(effect_id, card_id) {
            self.field_remove_effect(effect_id);
        }
        if self.cards[card_id.0 as usize].controller.is_some()
            && self.effect_is_disable_related(effect_id)
            && !is_field
        {
            let k = &self.cards[card_id.0 as usize];
            let check: Vec<CardId> = if kind & ty(c::EFFECT_TYPE_SINGLE) != 0 {
                vec![card_id]
            } else if kind & ty(c::EFFECT_TYPE_EQUIP) != 0 {
                k.equiping_target.into_iter().collect()
            } else if kind & ty(c::EFFECT_TYPE_TARGET) != 0 {
                k.target_cards.clone()
            } else {
                k.overlay_target.into_iter().collect()
            };
            for t in check {
                self.add_to_disable_check_list(t);
            }
        }
        // Removing an initial effect that a `Card.ReplaceEffect` copy replaced restores the card's own effects.
        let replaced = c::STATUS_EFFECT_REPLACED as u32;
        if flag & FLAG_INITIAL != 0
            && self.effects[effect_id.0 as usize].copy_id != 0
            && self.cards[card_id.0 as usize].status & replaced != 0
        {
            self.cards[card_id.0 as usize].status &= !replaced;
            let card_type = u64::from(self.cards[card_id.0 as usize].data.card_type);
            if card_type & c::TYPE_NORMAL == 0 || card_type & c::TYPE_PENDULUM != 0 {
                let initializing = c::STATUS_INITIALIZING as u32;
                self.cards[card_id.0 as usize].status |= initializing;
                let script = crate::card::script_code(&self.cards[card_id.0 as usize].data);
                let handle = self.cards[card_id.0 as usize].lua.clone();
                let mut errors = Vec::new();
                self.with_lua(|lua| {
                    lua.call_code_function(
                        script,
                        "initial_effect",
                        &[crate::script::lua::Param::Object(&handle)],
                        &mut |m| errors.push(m.to_owned()),
                    )
                });
                for e in errors {
                    self.host_mut().log(crate::api::LogKind::Error, &e);
                }
                self.cards[card_id.0 as usize].status &= !initializing;
            }
        }
        let fe = &mut self.field.effects;
        if flag & FLAG_OATH != 0 {
            fe.oath.retain(|&(e, _)| e != effect_id);
        }
        if reset_flag & 0x4000_0000 != 0 {
            fe.pheff.retain(|&e| e != effect_id);
        }
        if reset_flag & 0x8000_0000 != 0 {
            fe.cheff.retain(|&e| e != effect_id);
        }
        if flag & FLAG_COUNT_LIMIT != 0 {
            fe.rechargeable.retain(|&e| e != effect_id);
        }
        fe.reseted.push(effect_id);
        if code & 0xf_0000 == c::EFFECT_COUNTER_PERMIT && kind & ty(c::EFFECT_TYPE_SINGLE) != 0 {
            let kind = (code & 0xffff) as u16;
            if let Some(n) = self.cards[card_id.0 as usize].counters.remove(&kind) {
                let card = &self.cards[card_id.0 as usize];
                emit!(self, |w| {
                    w.u8(c::MSG_REMOVE_COUNTER as u8)
                        .u16(kind)
                        .u8(card.controller.map_or(2, crate::types::Player::id))
                        .u8(card.location)
                        .u8(card.sequence as u8)
                        .u16(n[0] + n[1]);
                });
            }
        }
        if flag & FLAG_CLIENT_HINT != 0 {
            let description = self.effects[effect_id.0 as usize].description;
            self.emit_card_hint(card_id, c::CHINT_DESC_REMOVE as u8, description);
        }
        if code == c::EFFECT_UNIQUE_CHECK {
            self.remove_unique_card(card_id);
            let k = &mut self.cards[card_id.0 as usize];
            k.unique_pos = [0; 2];
            k.unique_code = 0;
        }
        Ok(())
    }

    /// Upstream: `card::equip(target, send_msg)`.
    pub(crate) fn card_equip(&mut self, card: CardId, target: CardId, send_msg: bool) {
        if self.cards[card.0 as usize].equiping_target.is_some() {
            return;
        }
        let list = &mut self.cards[target.0 as usize].equiping_cards;
        if let Err(pos) = list.binary_search(&card) {
            list.insert(pos, card);
        }
        self.cards[card.0 as usize].equiping_target = Some(target);
        for e in self.cards[card.0 as usize].effects.equip.0.clone() {
            if self.effect_is_disable_related(e.1) {
                self.add_to_disable_check_list(target);
            }
        }
        if send_msg {
            let (a, b) = (&self.cards[card.0 as usize], &self.cards[target.0 as usize]);
            emit!(self, |w| {
                w.u8(c::MSG_EQUIP as u8);
                a.write_info_location(w);
                b.write_info_location(w);
            });
        }
    }

    /// Upstream: `card::unequip`.
    pub(crate) fn card_unequip(&mut self, card: CardId) {
        let Some(target) = self.cards[card.0 as usize].equiping_target else {
            return;
        };
        for e in self.cards[card.0 as usize].effects.equip.0.clone() {
            if self.effect_is_disable_related(e.1) {
                self.add_to_disable_check_list(target);
            }
        }
        self.cards[target.0 as usize]
            .equiping_cards
            .retain(|&x| x != card);
        let k = &mut self.cards[card.0 as usize];
        k.pre_equip_target = Some(target);
        k.equiping_target = None;
    }

    /// `MSG_CARD_HINT` for a card.
    pub(crate) fn emit_card_hint(&mut self, card_id: CardId, hint: u8, value: u64) {
        let card = &self.cards[card_id.0 as usize];
        emit!(self, |w| {
            w.u8(c::MSG_CARD_HINT as u8);
            card.write_info_location(w);
            w.u8(hint).u64(value);
        });
    }

    /// Upstream: `effect::reset(reset_level, reset_type)`.
    pub(crate) fn effect_reset(
        &mut self,
        effect_id: EffectId,
        mut level: u32,
        reset_type: u32,
    ) -> bool {
        let reset_event = u32::try_from(c::RESET_EVENT).unwrap();
        let (kind, code, flag, owner, handler) = {
            let e = &self.effects[effect_id.0 as usize];
            (e.kind, e.code, e.reset_flag, e.owner, e.handler)
        };
        if u64::from(reset_type) == c::RESET_EVENT {
            if flag & reset_event == 0 {
                return false;
            }
            if owner != handler {
                level &= !u32::try_from(c::RESET_DISABLE).unwrap();
            }
            level & 0xffff_0000 & flag != 0
        } else if u64::from(reset_type) == c::RESET_CARD {
            owner.is_some_and(|o| self.cards[o.0 as usize].data.code == level)
        } else if u64::from(reset_type) == c::RESET_PHASE {
            if flag & u32::try_from(c::RESET_PHASE).unwrap() == 0 {
                return false;
            }
            let pid = self.effect_handler_player(effect_id);
            let tp = self.infos.turn_player.id();
            let self_turn = flag & u32::try_from(c::RESET_SELF_TURN).unwrap() != 0 && pid == tp;
            let oppo_turn = flag & u32::try_from(c::RESET_OPPO_TURN).unwrap() != 0 && pid != tp;
            let e = &mut self.effects[effect_id.0 as usize];
            if (self_turn || oppo_turn) && level & 0x3ff & flag != 0 {
                e.reset_count = e.reset_count.wrapping_sub(1);
            }
            e.reset_count == 0
        } else if u64::from(reset_type) == c::RESET_CODE {
            code == level
                && kind & ty(c::EFFECT_TYPE_SINGLE) != 0
                && kind & ty(c::EFFECT_TYPE_ACTIONS) == 0
        } else if u64::from(reset_type) == c::RESET_COPY {
            self.effects[effect_id.0 as usize].copy_id == level as u16
        } else {
            false
        }
    }

    /// Upstream: `card::reset(id, reset_type)`. State this port does not track (counters,
    /// attack bookkeeping beyond `announce_count`, control-status effects) cannot be non-empty
    /// for an admitted effect, so only the tracked parts are applied.
    /// Upstream: `card::reset_effect_count` (the recharge of every count-limited effect inside).
    pub(crate) fn card_reset(&mut self, card_id: CardId, id: u32, reset_type: u32) {
        let t = u64::from(reset_type);
        if ![
            c::RESET_EVENT,
            c::RESET_PHASE,
            c::RESET_CODE,
            c::RESET_COPY,
            c::RESET_CARD,
        ]
        .contains(&t)
        {
            return;
        }
        if t == c::RESET_EVENT {
            let id64 = u64::from(id);
            let any = |mask: u64| id64 & mask != 0;
            self.cards[card_id.0 as usize]
                .relations
                .retain(|_, reset| *reset & 0xffff_0000 & id == 0);
            let base = c::RESET_TODECK
                | c::RESET_TOHAND
                | c::RESET_TOGRAVE
                | c::RESET_REMOVE
                | c::RESET_TEMP_REMOVE;
            if any(base | c::RESET_OVERLAY | c::RESET_MSCHANGE) {
                self.cards[card_id.0 as usize].relate_effect.clear();
            }
            if any(base | c::RESET_OVERLAY | c::RESET_MSCHANGE | c::RESET_LEAVE | c::RESET_TOFIELD)
            {
                let k = &mut self.cards[card_id.0 as usize];
                k.announce_count = 0;
                k.attack_announce_count = 0;
                k.attacked_count = 0;
                k.attacked_cards.clear();
                k.announced_cards.clear();
                k.indestructable_effects.clear();
                k.attack_all_target = true;
            }
            if any(base
                | c::RESET_OVERLAY
                | c::RESET_MSCHANGE
                | c::RESET_LEAVE
                | c::RESET_TOFIELD
                | c::RESET_TURN_SET)
            {
                self.cards[card_id.0 as usize].battled_cards.clear();
            }
            if any(base
                | c::RESET_OVERLAY
                | c::RESET_MSCHANGE
                | c::RESET_TOFIELD
                | c::RESET_TURN_SET)
            {
                self.cards[card_id.0 as usize].counters.clear();
            }
            if any(c::RESET_TOFIELD) {
                self.cards[card_id.0 as usize].pre_equip_target = None;
            }
            if any(c::RESET_DISABLE) {
                // the counters that only the disabled effect permits (`counters[kind][1]`) are removed, with a message
                let kinds: Vec<(u16, u16)> = self.cards[card_id.0 as usize]
                    .counters
                    .iter()
                    .filter(|(_, n)| n[1] > 0)
                    .map(|(&k, n)| (k, n[1]))
                    .collect();
                for (kind, n) in kinds {
                    let card = &self.cards[card_id.0 as usize];
                    emit!(self, |w| {
                        w.u8(c::MSG_REMOVE_COUNTER as u8)
                            .u16(kind)
                            .u8(card.controller.map_or(2, crate::types::Player::id))
                            .u8(card.location)
                            .u8(card.sequence as u8)
                            .u16(n);
                    });
                    let counters = &mut self.cards[card_id.0 as usize].counters;
                    if let Some(entry) = counters.get_mut(&kind) {
                        entry[1] = 0;
                        if entry[0] == 0 {
                            counters.remove(&kind);
                        }
                    }
                }
            }
            if any(base
                | c::RESET_OVERLAY
                | c::RESET_MSCHANGE
                | c::RESET_LEAVE
                | c::RESET_TOFIELD
                | c::RESET_TURN_SET)
            {
                // `reset_effect_count`: every count-limited effect of the card is recharged
                let fx = self.cards[card_id.0 as usize].effects.clone();
                let all: Vec<EffectId> =
                    [&fx.single, &fx.field, &fx.equip, &fx.target, &fx.xmaterial]
                        .into_iter()
                        .flat_map(|k| k.0.iter().map(|&(_, e)| e))
                        .collect();
                for e in all {
                    self.effect_recharge(e);
                }
                // the zones an `EFFECT_DISABLE_FIELD` of the card chose are forgotten
                for e in self.cards[card_id.0 as usize]
                    .effects
                    .field
                    .range(c::EFFECT_DISABLE_FIELD as u32)
                {
                    self.effects[e.0 as usize].value = 0;
                }
            }
            // an extra-zone effect of the card keeps only its count, not the zones it chose
            if any(base | c::RESET_LEAVE | c::RESET_TOFIELD | c::RESET_TURN_SET | c::RESET_CONTROL)
            {
                for code in [c::EFFECT_USE_EXTRA_MZONE, c::EFFECT_USE_EXTRA_SZONE] {
                    for e in self.cards[card_id.0 as usize]
                        .effects
                        .field
                        .range(code as u32)
                    {
                        self.effects[e.0 as usize].value &= 0xffff;
                    }
                }
            }
            // a conditional or field control effect is frozen into a plain single one when the card is turned face-down
            if any(c::RESET_TURN_SET) {
                if let (_, Some(pe)) = self.card_refresh_control_status(card_id) {
                    let (pkind, pcondition) = {
                        let d = &self.effects[pe.0 as usize];
                        (u64::from(d.kind), d.condition)
                    };
                    if pkind & c::EFFECT_TYPE_SINGLE == 0 || pcondition != 0 {
                        let mut e = EffectData::new(Some(card_id), crate::chain::PLAYER_NONE);
                        e.handler = Some(card_id);
                        e.kind = u16::try_from(c::EFFECT_TYPE_SINGLE).expect("fits");
                        e.code = u32::try_from(c::EFFECT_SET_CONTROL).expect("fits");
                        e.value = self.cards[card_id.0 as usize]
                            .controller
                            .map_or(0, |p| i32::from(p.id()))
                            as _;
                        e.flag[0] = 0x0000_0400; // CANNOT_DISABLE
                        e.reset_flag = (c::RESET_EVENT | 0xec_0000) as u32;
                        self.effects.push(e);
                        let id = EffectId(
                            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
                        );
                        self.card_add_effect(card_id, id)
                            .expect("a control effect is always registrable");
                    }
                }
            }
        }
        let fx = self.cards[card_id.0 as usize].effects.clone();
        let mut all: Vec<EffectId> = [&fx.single, &fx.field, &fx.equip, &fx.target, &fx.xmaterial]
            .into_iter()
            .flat_map(|k| k.0.iter().map(|&(_, e)| e))
            .collect();
        // upstream walks `card::indexer`, an `unordered_map` keyed by pointer: libstdc++ yields the newest insertion
        // first when the buckets do not collide, which newest-effect-first reproduces (the order of the
        // CHINT_DESC_REMOVE hints and of the other removal messages)
        all.sort_by_key(|e| std::cmp::Reverse(e.0));
        for e in all {
            if self.effect_reset(e, id, reset_type) {
                self.card_remove_effect(card_id, e)
                    .expect("registration refused effects that cannot be removed");
            }
        }
    }

    /// Takes an effect off the field or its card: upstream's
    /// `if FIELD_ONLY remove_effect(e) else e->handler->remove_effect(e)` of the sweeps.
    pub(crate) fn remove_swept_effect(&mut self, e: EffectId) {
        let (field_only, handler) = {
            let d = &self.effects[e.0 as usize];
            (d.flag[0] & FLAG_FIELD_ONLY != 0, d.handler)
        };
        if field_only {
            self.field_remove_global_effect(e);
        } else {
            self.card_remove_effect(handler.expect("a registered effect has a handler"), e)
                .expect("registration refused effects that cannot be removed");
        }
    }

    /// Upstream: `field::reset_phase(phase)`.
    pub(crate) fn reset_phase(&mut self, phase: u32) {
        // upstream's `pheff` is an `unordered_set<effect*>`: libstdc++ iterates distinct buckets newest first
        let mut list = self.field.effects.pheff.clone();
        list.reverse();
        for e in list {
            if self.effect_reset(e, phase, u32::try_from(c::RESET_PHASE).unwrap()) {
                self.remove_swept_effect(e);
            }
        }
    }

    /// Upstream: `field::reset_chain`.
    pub(crate) fn reset_chain(&mut self) {
        let limits = std::mem::take(&mut self.core.chains.chain_limit_p);
        self.release_chain_limits(&limits);
        self.core.counts.effect_count_code_chain.clear();
        // upstream's `cheff` is an `unordered_set<effect*>`: libstdc++ iterates distinct buckets newest first
        let mut list = self.field.effects.cheff.clone();
        list.reverse();
        for e in list {
            self.remove_swept_effect(e);
        }
    }

    /// Upstream: `effect::recharge`.
    pub(crate) fn effect_recharge(&mut self, e: EffectId) {
        let d = &mut self.effects[e.0 as usize];
        if d.flag[0] & FLAG_COUNT_LIMIT != 0 {
            d.count_limit = d.count_limit_max;
        }
    }

    /// The turn-start recharge of `Turn` step 1: count-limited effects not marked `NO_TURN_RESET`.
    pub(crate) fn recharge_effects(&mut self) {
        let list = self.field.effects.rechargeable.clone();
        for e in list {
            if self.effects[e.0 as usize].flag[0] & FLAG_NO_TURN_RESET == 0 {
                self.effect_recharge(e);
            }
        }
    }

    /// Upstream: `field::add_effect(peffect, owner_player)`, the `Duel.RegisterEffect` path. An
    /// effect without a handler becomes a field-only effect owned by `owner_player`.
    pub(crate) fn field_add_effect_for(
        &mut self,
        effect_id: EffectId,
        owner_player: u8,
    ) -> Result<(), String> {
        if self.effects[effect_id.0 as usize].handler.is_none() {
            let owner = self.effects[effect_id.0 as usize]
                .owner
                .ok_or("an effect without an owner cannot be registered")?;
            let id = self.field.next_field_id();
            let e = &mut self.effects[effect_id.0 as usize];
            e.flag[0] |= FLAG_FIELD_ONLY;
            e.handler = Some(owner);
            e.effect_owner = owner_player;
            e.id = id;
            e.initial_id = id;
        }
        self.field_add_effect(effect_id)?;
        let (flag, reset_flag, description, s_range, o_range, owner_player) = {
            let e = &self.effects[effect_id.0 as usize];
            (
                e.flag[0],
                e.reset_flag,
                e.description,
                e.s_range,
                e.o_range,
                e.effect_owner,
            )
        };
        if flag & FLAG_FIELD_ONLY == 0 {
            return Ok(());
        }
        if self.effect_is_disable_related(effect_id) {
            self.update_disable_check_list(effect_id);
        }
        let reason = self.core.reason_effect;
        let fe = &mut self.field.effects;
        if flag & FLAG_OATH != 0 {
            fe.oath.push((effect_id, reason));
        }
        if reset_flag & 0x4000_0000 != 0 {
            fe.pheff.push(effect_id);
        }
        if reset_flag & 0x8000_0000 != 0 {
            fe.cheff.push(effect_id);
        }
        if flag & FLAG_COUNT_LIMIT != 0 {
            fe.rechargeable.push(effect_id);
        }
        self.emit_player_hints(
            flag,
            description,
            s_range,
            o_range,
            owner_player,
            c::PHINT_DESC_ADD as u8,
        );
        Ok(())
    }

    /// The `MSG_PLAYER_HINT` pair of `add_effect` / `remove_effect` for a player-targeted hint.
    fn emit_player_hints(
        &mut self,
        flag: u32,
        description: u64,
        s_range: u16,
        o_range: u16,
        owner_player: u8,
        hint: u8,
    ) {
        if flag & FLAG_PLAYER_TARGET == 0 || flag & FLAG_CLIENT_HINT == 0 {
            return;
        }
        let mut target = [false; 2];
        if s_range != 0 {
            target[usize::from(owner_player & 1)] = true;
        }
        if o_range != 0 {
            target[usize::from(1 - (owner_player & 1))] = true;
        }
        for (player, hit) in target.into_iter().enumerate() {
            if hit {
                emit!(self, |w| {
                    w.u8(c::MSG_PLAYER_HINT as u8)
                        .u8(player as u8)
                        .u8(hint)
                        .u64(description);
                });
            }
        }
    }

    /// Upstream: `field::remove_effect` for a field-only effect (and the container part of any).
    pub(crate) fn field_remove_global_effect(&mut self, effect_id: EffectId) {
        if !self.field_remove_effect(effect_id) {
            return;
        }
        let (flag, reset_flag, description, s_range, o_range, owner_player) = {
            let e = &self.effects[effect_id.0 as usize];
            (
                e.flag[0],
                e.reset_flag,
                e.description,
                e.s_range,
                e.o_range,
                e.effect_owner,
            )
        };
        if flag & FLAG_FIELD_ONLY == 0 {
            return;
        }
        if self.effect_is_disable_related(effect_id) {
            self.update_disable_check_list(effect_id);
        }
        let fe = &mut self.field.effects;
        fe.oath.retain(|&(e, _)| e != effect_id);
        if reset_flag & 0x4000_0000 != 0 {
            fe.pheff.retain(|&e| e != effect_id);
        }
        if reset_flag & 0x8000_0000 != 0 {
            fe.cheff.retain(|&e| e != effect_id);
        }
        if flag & FLAG_COUNT_LIMIT != 0 {
            fe.rechargeable.retain(|&e| e != effect_id);
        }
        fe.reseted.push(effect_id);
        self.emit_player_hints(
            flag,
            description,
            s_range,
            o_range,
            owner_player,
            c::PHINT_DESC_REMOVE as u8,
        );
    }

    /// `Effect:Reset()`.
    pub(crate) fn effect_object_reset(&mut self, effect_id: EffectId) {
        let (owner, flag, handler) = {
            let d = &self.effects[effect_id.0 as usize];
            (d.owner, d.flag[0], d.handler)
        };
        if owner.is_none() {
            return;
        }
        if flag & FLAG_FIELD_ONLY != 0 {
            self.field_remove_global_effect(effect_id);
        } else if let Some(h) = handler {
            self.card_remove_effect(h, effect_id)
                .expect("registration refused effects that cannot be removed");
        } else {
            self.field.effects.reseted.push(effect_id);
        }
    }

    /// Upstream: `field::add_effect` for an effect whose handler is set.
    fn field_add_effect(&mut self, effect_id: EffectId) -> Result<(), String> {
        let (kind, code, owner) = {
            let e = &self.effects[effect_id.0 as usize];
            (e.kind, e.code, e.owner)
        };
        let code64 = u64::from(code);
        if let Some(owner) = owner {
            self.effects[effect_id.0 as usize].card_type =
                self.cards[owner.0 as usize].data.card_type;
        }
        if code64 == c::EFFECT_REMOVE_BRAINWASHING && kind & ty(c::EFFECT_TYPE_ACTIONS) == 0 {
            self.core.adjust.brainwashing_check = true;
        }
        if code64 == c::EFFECT_REVERSE_DECK && kind & ty(c::EFFECT_TYPE_ACTIONS) == 0 {
            self.core.adjust.deck_reverse_check = true;
        }
        if code64 == c::EVENT_DETACH_MATERIAL {
            self.core.adjust.detach_event = true;
        }
        let fe = &mut self.field.effects;
        let t = |x: u64| kind & ty(x) != 0;
        let container = if kind & ty(c::EFFECT_TYPE_ACTIONS) == 0 {
            &mut fe.aura
        } else if t(c::EFFECT_TYPE_IGNITION) {
            &mut fe.ignition
        } else if t(c::EFFECT_TYPE_TRIGGER_O) && t(c::EFFECT_TYPE_FIELD) {
            &mut fe.trigger_o
        } else if t(c::EFFECT_TYPE_TRIGGER_F) && t(c::EFFECT_TYPE_FIELD) {
            &mut fe.trigger_f
        } else if t(c::EFFECT_TYPE_QUICK_O) {
            &mut fe.quick_o
        } else if t(c::EFFECT_TYPE_QUICK_F) {
            &mut fe.quick_f
        } else if t(c::EFFECT_TYPE_ACTIVATE) {
            &mut fe.activate
        } else if t(c::EFFECT_TYPE_CONTINUOUS) {
            &mut fe.continuous
        } else {
            return Ok(());
        };
        container.emplace(code, effect_id);
        if kind & ty(c::EFFECT_TYPE_ACTIONS) == 0
            && code64 == c::EFFECT_SPSUMMON_COUNT_LIMIT
            && !fe.spsummon_count_eff.contains(&effect_id)
        {
            fe.spsummon_count_eff.push(effect_id);
        }
        // upstream `field::add_effect`: a grant effect starts with no gained effects
        if kind & ty(c::EFFECT_TYPE_ACTIONS) == 0
            && kind & ty(c::EFFECT_TYPE_GRANT) != 0
            && !self.field.effects.grant.iter().any(|g| g.0 == effect_id)
        {
            self.field.effects.grant.push((effect_id, Vec::new()));
        }
        Ok(())
    }

    /// Upstream: `field::erase_grant_effect`: the effects a grant effect gave are taken off their cards.
    fn erase_grant_effect(&mut self, effect_id: EffectId) {
        let Some(at) = self
            .field
            .effects
            .grant
            .iter()
            .position(|g| g.0 == effect_id)
        else {
            return;
        };
        let (_, gained) = self.field.effects.grant.remove(at);
        for (card, ceffect) in gained {
            let _ = self.card_remove_effect(card, ceffect);
        }
    }

    /// Upstream: `effect::clone()` (without the majestic variant): an unregistered copy that owns its own function references.
    fn effect_clone_for_grant(&mut self, id: EffectId) -> EffectId {
        let src = self.effects[id.0 as usize].clone();
        let new_id = EffectId(u32::try_from(self.effects.len()).expect("effect count fits u32"));
        self.effects.push(crate::script::effect::EffectData::new(
            src.owner,
            self.core.reason_player,
        ));
        let handle =
            self.lua_mut()
                .register_object(crate::script::lua::ObjKind::Effect, new_id.0, false);
        let (condition, cost, target, operation, label_object, value) = self.with_lua(|l| {
            let value = if src.flag[0] & FLAG_FUNC_VALUE != 0 {
                l.clone_ref(src.value)
            } else {
                src.value
            };
            (
                l.clone_ref(src.condition),
                l.clone_ref(src.cost),
                l.clone_ref(src.target),
                l.clone_ref(src.operation),
                l.clone_ref(src.label_object),
                value,
            )
        });
        self.effects[new_id.0 as usize] = crate::script::effect::EffectData {
            handler: None,
            lua: handle,
            condition,
            cost,
            target,
            operation,
            label_object,
            value,
            ..src
        };
        new_id
    }

    /// Upstream: `field::adjust_grant_effect`: gives and takes away the effects the grant effects grant. Whether anything changed.
    pub(crate) fn adjust_grant_effect(&mut self) -> bool {
        let mut keys: Vec<EffectId> = self.field.effects.grant.iter().map(|g| g.0).collect();
        keys.sort_by_key(|e| self.effects[e.0 as usize].initial_id);
        let mut adjusted = false;
        for peffect in keys {
            let Some(crate::script::lua::ObjRef::Live(
                crate::script::lua::ObjKind::Effect,
                geffect,
            )) = self.effect_get_label_object(peffect)
            else {
                continue;
            };
            let geffect = EffectId(geffect);
            let mut cset: Vec<CardId> = if self.effect_is_available(peffect) {
                self.filter_affected_cards(peffect)
            } else {
                Vec::new()
            };
            cset.sort_unstable();
            cset.dedup();
            let gained: Vec<(CardId, EffectId)> =
                match self.field.effects.grant.iter().find(|g| g.0 == peffect) {
                    Some(g) => g.1.clone(),
                    None => continue,
                };
            let mut add_set = Vec::new();
            for &pcard in &cset {
                if self.card_is_affected_by(pcard, Some(peffect))
                    && !gained.iter().any(|g| g.0 == pcard)
                {
                    add_set.push(pcard);
                }
            }
            let mut remove_set = Vec::new();
            for &(pcard, _) in &gained {
                if !self.card_is_affected_by(pcard, Some(peffect)) || !cset.contains(&pcard) {
                    remove_set.push(pcard);
                }
            }
            remove_set.sort_unstable();
            for &pcard in &add_set {
                let ceffect = self.effect_clone_for_grant(geffect);
                self.effects[ceffect.0 as usize].owner = Some(pcard);
                let _ = self.card_add_effect(pcard, ceffect);
                if let Some(g) = self.field.effects.grant.iter_mut().find(|g| g.0 == peffect) {
                    g.1.push((pcard, ceffect));
                }
            }
            for &pcard in &remove_set {
                let Some(g) = self.field.effects.grant.iter_mut().find(|g| g.0 == peffect) else {
                    break;
                };
                if let Some(at) = g.1.iter().position(|x| x.0 == pcard) {
                    let (_, ceffect) = g.1.remove(at);
                    let _ = self.card_remove_effect(pcard, ceffect);
                }
            }
            if !add_set.is_empty() || !remove_set.is_empty() {
                adjusted = true;
            }
        }
        adjusted
    }
}

impl Duel {
    /// Whether the effect belongs in the field registry for this card's current place.
    /// Upstream: the condition shared by `apply_field_effect` and `cancel_field_effect`.
    fn registers_on_field(&self, effect_id: EffectId, card_id: CardId) -> bool {
        let e = &self.effects[effect_id.0 as usize];
        let card = &self.cards[card_id.0 as usize];
        in_range(e, card, card.overlay_target.is_some())
            || (e.range & u16::try_from(c::LOCATION_HAND).unwrap() != 0
                && e.kind & ty(c::EFFECT_TYPE_TRIGGER_O) != 0
                && u64::from(e.code) & c::EVENT_PHASE == 0)
    }

    /// Upstream: `card::apply_field_effect`. Unique-card handling and the summon counters are not
    /// ported (no card can carry them yet).
    pub(crate) fn card_apply_field_effect(&mut self, card_id: CardId) -> Result<(), String> {
        if self.cards[card_id.0 as usize].controller.is_none() {
            return Ok(());
        }
        let list = self.cards[card_id.0 as usize].effects.field.0.clone();
        for (_, effect) in list {
            if self.registers_on_field(effect, card_id) {
                self.field_add_effect(effect)?;
            }
        }
        let k = &self.cards[card_id.0 as usize];
        if k.unique_code != 0 && u32::from(k.location) & k.unique_location != 0 {
            self.add_unique_card(card_id);
        }
        let k = &mut self.cards[card_id.0 as usize];
        k.spsummon_counter = [0; 2];
        k.spsummon_counter_rst = [0; 2];
        Ok(())
    }

    /// Upstream: `field::add_unique_card`.
    pub(crate) fn add_unique_card(&mut self, card_id: CardId) {
        let k = &mut self.cards[card_id.0 as usize];
        let Some(con) = k.controller else { return };
        let pos = k.unique_pos;
        k.unique_fieldid = 0;
        if pos[0] != 0 {
            self.core.adjust.unique_cards[usize::from(con.id())].insert(card_id);
        }
        if pos[1] != 0 {
            self.core.adjust.unique_cards[usize::from(con.opponent().id())].insert(card_id);
        }
    }

    /// Upstream: `field::remove_unique_card`.
    pub(crate) fn remove_unique_card(&mut self, card_id: CardId) {
        let k = &self.cards[card_id.0 as usize];
        let Some(con) = k.controller else { return };
        let pos = k.unique_pos;
        if pos[0] != 0 {
            self.core.adjust.unique_cards[usize::from(con.id())].remove(&card_id);
        }
        if pos[1] != 0 {
            self.core.adjust.unique_cards[usize::from(con.opponent().id())].remove(&card_id);
        }
    }

    /// The `check_unique_onfield` marking after a card changes its field id: a violation sets `u32::MAX`.
    pub(crate) fn mark_unique_violation(&mut self, card_id: CardId) {
        let k = &self.cards[card_id.0 as usize];
        let (Some(con), loc) = (k.controller, u32::from(k.location)) else {
            return;
        };
        if self.check_unique_onfield(card_id, con.id(), loc, None) {
            self.cards[card_id.0 as usize].unique_fieldid = u32::MAX;
        }
    }

    /// Upstream: `card::cancel_field_effect`.
    pub(crate) fn card_cancel_field_effect(&mut self, card_id: CardId) {
        if self.cards[card_id.0 as usize].controller.is_none() {
            return;
        }
        let k = &self.cards[card_id.0 as usize];
        if k.unique_code != 0 && u32::from(k.location) & k.unique_location != 0 {
            self.remove_unique_card(card_id);
        }
        let list = self.cards[card_id.0 as usize].effects.field.0.clone();
        for (_, effect) in list {
            if self.registers_on_field(effect, card_id) {
                self.field_remove_effect(effect);
            }
        }
    }

    /// Upstream: `field::remove_effect`'s container part; whether the effect was registered.
    fn field_remove_effect(&mut self, effect_id: EffectId) -> bool {
        let grant = u64::from(self.effects[effect_id.0 as usize].kind)
            & (c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_GRANT)
            == c::EFFECT_TYPE_GRANT;
        let fe = &mut self.field.effects;
        let mut found = false;
        fe.spsummon_count_eff.retain(|&e| e != effect_id);
        for container in [
            &mut fe.aura,
            &mut fe.ignition,
            &mut fe.trigger_o,
            &mut fe.trigger_f,
            &mut fe.quick_o,
            &mut fe.quick_f,
            &mut fe.activate,
            &mut fe.continuous,
        ] {
            if let Some(at) = container.0.iter().position(|&(_, e)| e == effect_id) {
                container.0.remove(at);
                found = true;
                break;
            }
        }
        if found && grant {
            self.erase_grant_effect(effect_id);
        }
        found
    }

    /// Upstream: `card::enable_field_effect` without the disable bookkeeping (nothing can be
    /// disabled yet): flips `STATUS_EFFECT_ENABLED` and, when enabling, gives the in-range
    /// effects fresh ids from the shared counter.
    pub(crate) fn card_enable_field_effect(&mut self, card_id: CardId, enabled: bool) {
        let card = &self.cards[card_id.0 as usize];
        if card.location == 0 {
            return;
        }
        let on = u64::from(card.status) & c::STATUS_EFFECT_ENABLED != 0;
        if enabled == on {
            return;
        }
        self.card_refresh_disable_status(card_id);
        let bit = u32::try_from(c::STATUS_EFFECT_ENABLED).unwrap();
        if !enabled {
            self.cards[card_id.0 as usize].status &= !bit;
            self.disable_related_after_enable(card_id);
            return;
        }
        self.cards[card_id.0 as usize].status |= bit;
        let fx = self.cards[card_id.0 as usize].effects.clone();
        let in_szone = self.cards[card_id.0 as usize].location == crate::field::SZONE;
        let renumber = |ids: &EffectContainer,
                        only_in_range: bool,
                        single_range_only: bool,
                        effects: &mut Vec<EffectData>,
                        field: &mut crate::field::Field,
                        card: &Card| {
            for &(_, e) in &ids.0 {
                let data = &mut effects[e.0 as usize];
                let ok = (!single_range_only || data.flag[0] & FLAG_SINGLE_RANGE != 0)
                    && (!only_in_range || in_range(data, card, card.overlay_target.is_some()));
                if ok {
                    data.id = field.next_field_id();
                }
            }
        };
        let card = self.cards[card_id.0 as usize].clone();
        renumber(
            &fx.single,
            true,
            true,
            &mut self.effects,
            &mut self.field,
            &card,
        );
        renumber(
            &fx.field,
            true,
            false,
            &mut self.effects,
            &mut self.field,
            &card,
        );
        if in_szone {
            renumber(
                &fx.equip,
                false,
                false,
                &mut self.effects,
                &mut self.field,
                &card,
            );
        }
        renumber(
            &fx.target,
            true,
            false,
            &mut self.effects,
            &mut self.field,
            &card,
        );
        if u64::from(self.cards[card_id.0 as usize].status) & c::STATUS_DISABLED != 0 {
            self.card_reset(
                card_id,
                u32::try_from(c::RESET_DISABLE).unwrap(),
                u32::try_from(c::RESET_EVENT).unwrap(),
            );
        }
        self.disable_related_after_enable(card_id);
    }

    /// The tail of `card::enable_field_effect`: a card that is neither disabled nor forbidden
    /// marks the cards its disable-related effects touch.
    fn disable_related_after_enable(&mut self, card_id: CardId) {
        if u64::from(self.cards[card_id.0 as usize].status)
            & (c::STATUS_DISABLED | c::STATUS_FORBIDDEN)
            != 0
        {
            return;
        }
        self.card_filter_disable_related_cards(card_id);
    }

    /// Places a card and applies its field effects. Upstream: `field::add_card`.
    pub(crate) fn place_card(
        &mut self,
        player: crate::types::Player,
        id: CardId,
        location: u8,
        sequence: u32,
    ) -> bool {
        self.place_card_z(player, id, location, sequence, false)
    }

    /// [`Self::place_card`] with the Pendulum Zone flag (`field::add_card(..., pzone)`).
    pub(crate) fn place_card_z(
        &mut self,
        player: crate::types::Player,
        id: CardId,
        location: u8,
        sequence: u32,
        pzone: bool,
    ) -> bool {
        let placed = self
            .field
            .add_card(&mut self.cards, player, id, location, sequence, pzone);
        if placed {
            let (loc, reason) = (
                self.cards[id.0 as usize].location,
                self.cards[id.0 as usize].reason,
            );
            if !self.core.adjust.shuffle_check_disabled {
                if loc == crate::field::DECK && sequence > 1 {
                    self.core.adjust.shuffle_deck_check[usize::from(player.id())] = true;
                }
                if loc == crate::field::HAND && reason & c::REASON_DRAW as u32 == 0 {
                    self.core.adjust.shuffle_hand_check[usize::from(player.id())] = true;
                }
            }
            if loc == crate::field::HAND {
                // upstream add_card: `sendto_param.position = EFFECT_PUBLIC ? FACEUP : FACEDOWN`
                let public = self
                    .card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32)
                    .is_some();
                self.cards[id.0 as usize].sendto.position = if public {
                    c::POS_FACEUP
                } else {
                    c::POS_FACEDOWN
                } as u32;
            }
            self.card_apply_field_effect(id)
                .expect("field effects were validated at registration");
            self.mark_unique_violation(id);
        }
        placed
    }

    /// Takes a card off the field after cancelling its field effects. Upstream: `field::remove_card`.
    pub(crate) fn unplace_card(&mut self, id: CardId) {
        self.card_cancel_field_effect(id);
        let (loc, ctl) = (
            self.cards[id.0 as usize].location,
            self.cards[id.0 as usize].controller,
        );
        self.field.remove_card(&mut self.cards, id);
        // a card leaving the deck asks for a shuffle, and every removal during a chain is "just sent"
        if loc == crate::field::DECK && !self.core.adjust.shuffle_check_disabled {
            if let Some(p) = ctl {
                self.core.adjust.shuffle_deck_check[usize::from(p.id())] = true;
            }
        }
        if !self.core.chains.current_chain.is_empty()
            && !self.core.chains.just_sent_cards.contains(&id)
        {
            self.core.chains.just_sent_cards.push(id);
        }
    }
}

impl Duel {
    /// Upstream: `effect::get_value(card*, extraargs)` (and the effect-less overloads when `card`
    /// is `None`). A plain value is returned as is; a function value is called with the effect, the card (if
    /// any), and `extra`, and its first result is returned (0 for none or a non-number).
    pub(crate) fn effect_get_value(
        &mut self,
        effect_id: EffectId,
        card: Option<CardId>,
        extra: &[i64],
    ) -> i64 {
        self.effect_get_values(effect_id, card, extra)
            .first()
            .copied()
            .unwrap_or(0)
    }

    /// Upstream: `effect::get_value(.., std::vector<lua_Integer>&)`: every result of a function
    /// value, or the one plain value.
    pub(crate) fn effect_get_values(
        &mut self,
        effect_id: EffectId,
        card: Option<CardId>,
        extra: &[i64],
    ) -> Vec<i64> {
        let e = &self.effects[effect_id.0 as usize];
        if e.flag[0] & FLAG_FUNC_VALUE == 0 {
            return vec![i64::from(e.value)];
        }
        let function = e.value;
        let effect_handle = e.lua.clone();
        let card_handle = card.map(|c| self.cards[c.0 as usize].lua.clone());
        let mut errors = Vec::new();
        let out = self.with_lua(|lua| {
            let mut params = Vec::new();
            // upstream pushes the effect to the front: (effect, card, extra...)
            params.push(crate::script::lua::Param::Object(&effect_handle));
            if let Some(h) = &card_handle {
                params.push(crate::script::lua::Param::Object(h));
            }
            params.extend(extra.iter().map(|&v| crate::script::lua::Param::Int(v)));
            lua.call_value_function(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        out.unwrap_or_default()
    }

    /// `effect::get_value(paramcount)` for a mixed parameter list: `(effect, args...)`; the first result, 0 for none.
    pub(crate) fn effect_get_value_args(&mut self, effect_id: EffectId, args: &[CArg]) -> i64 {
        let e = &self.effects[effect_id.0 as usize];
        if e.flag[0] & FLAG_FUNC_VALUE == 0 {
            return i64::from(e.value);
        }
        let function = e.value;
        let effect_handle = e.lua.clone();
        let handles: Vec<Option<crate::script::lua::ObjHandle>> = args
            .iter()
            .map(|a| match *a {
                CArg::Effect(Some(e)) => Some(self.effects[e.0 as usize].lua.clone()),
                CArg::Card(c) => Some(self.cards[c.0 as usize].lua.clone()),
                CArg::OptCard(c) => {
                    Some(c.map_or_else(crate::script::lua::ObjHandle::default, |c| {
                        self.cards[c.0 as usize].lua.clone()
                    }))
                }
                CArg::Effect(None) => Some(crate::script::lua::ObjHandle::default()),
                CArg::Group(g) => Some(self.handle_of_group(g)),
                CArg::Int(_) | CArg::Bool(_) => None,
            })
            .collect();
        let mut errors = Vec::new();
        let out = self.with_lua(|lua| {
            let mut params = vec![crate::script::lua::Param::Object(&effect_handle)];
            for (a, h) in args.iter().zip(&handles) {
                params.push(match (a, h) {
                    (CArg::Int(v), _) => crate::script::lua::Param::Int(*v),
                    (CArg::Bool(v), _) => crate::script::lua::Param::Bool(*v),
                    (_, Some(h)) => crate::script::lua::Param::Object(h),
                    _ => crate::script::lua::Param::Int(0),
                });
            }
            lua.call_value_function(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        out.unwrap_or_default().first().copied().unwrap_or(0)
    }

    /// Like [`Self::effect_get_values`] with card parameters that may be nil: `(effect, cards...)`.
    pub(crate) fn effect_get_values_cards(
        &mut self,
        effect_id: EffectId,
        cards: &[Option<CardId>],
    ) -> Vec<i64> {
        let e = &self.effects[effect_id.0 as usize];
        if e.flag[0] & FLAG_FUNC_VALUE == 0 {
            return vec![i64::from(e.value)];
        }
        let function = e.value;
        let effect_handle = e.lua.clone();
        let handles: Vec<crate::script::lua::ObjHandle> = cards
            .iter()
            .map(|c| c.map_or_else(Default::default, |c| self.cards[c.0 as usize].lua.clone()))
            .collect();
        let mut errors = Vec::new();
        let out = self.with_lua(|lua| {
            let mut params = vec![crate::script::lua::Param::Object(&effect_handle)];
            params.extend(handles.iter().map(crate::script::lua::Param::Object));
            lua.call_value_function(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        out.unwrap_or_default()
    }

    /// Upstream: `effect::check_value_condition`: a plain value is true when non-zero; a function value is called
    /// with the effect followed by `extra`.
    pub(crate) fn effect_check_value_condition(
        &mut self,
        effect_id: EffectId,
        extra: &[CArg],
    ) -> bool {
        let e = &self.effects[effect_id.0 as usize];
        if e.flag[0] & FLAG_FUNC_VALUE == 0 {
            return e.value != 0;
        }
        let function = e.value;
        let mut args = vec![CArg::Effect(Some(effect_id))];
        args.extend_from_slice(extra);
        self.check_condition_args(function, &args)
    }

    /// Upstream: `card::check_unique_code`: whether `other` matches the uniqueness rule of `ucard` (a code, or the
    /// predicate `Card:SetUniqueOnField` was given: `unique_code == 1`, called with `other`).
    pub(crate) fn card_check_unique_code(&mut self, ucard: CardId, other: CardId) -> bool {
        let (ucode, function) = {
            let k = &self.cards[ucard.0 as usize];
            (k.unique_code, k.unique_function)
        };
        if ucode == 0 {
            return false;
        }
        if ucode == 1 {
            return self.get_function_value_args(function, &[CArg::Card(other)]) != 0;
        }
        let (c1, c2) = (self.card_get_code(other), self.card_get_another_code(other));
        c1 == ucode || (c2 != 0 && c2 == ucode)
    }

    /// `interpreter::get_function_value(function, n)`: the first result of the registry function as an integer
    /// (a boolean as 0/1); 0 when the handle is 0 or the call fails (the error is logged).
    pub(crate) fn get_function_value_args(&mut self, function: i32, args: &[CArg]) -> i64 {
        if function == 0 {
            return 0;
        }
        let handles: Vec<Option<crate::script::lua::ObjHandle>> = args
            .iter()
            .map(|a| match *a {
                CArg::Effect(Some(e)) => Some(self.effects[e.0 as usize].lua.clone()),
                CArg::Card(c) => Some(self.cards[c.0 as usize].lua.clone()),
                CArg::OptCard(c) => {
                    Some(c.map_or_else(crate::script::lua::ObjHandle::default, |c| {
                        self.cards[c.0 as usize].lua.clone()
                    }))
                }
                CArg::Effect(None) => Some(crate::script::lua::ObjHandle::default()),
                CArg::Group(g) => Some(self.handle_of_group(g)),
                CArg::Int(_) | CArg::Bool(_) => None,
            })
            .collect();
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let params: Vec<crate::script::lua::Param<'_>> = args
                .iter()
                .zip(&handles)
                .map(|(a, h)| match (a, h) {
                    (CArg::Int(v), _) => crate::script::lua::Param::Int(*v),
                    (CArg::Bool(v), _) => crate::script::lua::Param::Bool(*v),
                    (_, Some(h)) => crate::script::lua::Param::Object(h),
                    _ => crate::script::lua::Param::Int(0),
                })
                .collect();
            lua.call_value_function(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        result.and_then(|v| v.first().copied()).unwrap_or(0)
    }

    /// `interpreter::check_condition(function, n)` with a mix of effect, card and integer parameters.
    pub(crate) fn check_condition_args(&mut self, function: i32, args: &[CArg]) -> bool {
        if function == 0 {
            return true;
        }
        let handles: Vec<Option<crate::script::lua::ObjHandle>> = args
            .iter()
            .map(|a| match *a {
                CArg::Effect(Some(e)) => Some(self.effects[e.0 as usize].lua.clone()),
                CArg::Card(c) => Some(self.cards[c.0 as usize].lua.clone()),
                CArg::OptCard(c) => {
                    Some(c.map_or_else(crate::script::lua::ObjHandle::default, |c| {
                        self.cards[c.0 as usize].lua.clone()
                    }))
                }
                CArg::Effect(None) => Some(crate::script::lua::ObjHandle::default()),
                CArg::Group(g) => Some(self.handle_of_group(g)),
                CArg::Int(_) | CArg::Bool(_) => None,
            })
            .collect();
        let mut errors = Vec::new();
        let result = self.with_lua(|lua| {
            let params: Vec<crate::script::lua::Param<'_>> = args
                .iter()
                .zip(&handles)
                .map(|(a, h)| match (a, h) {
                    (CArg::Int(v), _) => crate::script::lua::Param::Int(*v),
                    (CArg::Bool(v), _) => crate::script::lua::Param::Bool(*v),
                    (_, Some(h)) => crate::script::lua::Param::Object(h),
                    _ => crate::script::lua::Param::Int(0),
                })
                .collect();
            lua.call_condition(function, &params, &mut |m| errors.push(m.to_owned()))
        });
        for m in errors {
            self.host_mut().log(crate::api::LogKind::Error, &m);
        }
        result
    }
}

/// An argument of [`Duel::check_condition_args`]. Upstream: `LuaParam`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CArg {
    /// An effect, or nil.
    Effect(Option<EffectId>),
    /// A card.
    Card(CardId),
    /// A card, or nil.
    OptCard(Option<CardId>),
    /// An integer.
    Int(i64),
    /// A group, or nil.
    Group(Option<crate::ids::GroupId>),
    /// A boolean.
    Bool(bool),
}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn the_store_reports_which_effects_were_written() {
        let mut s = EffectStore::default();
        for _ in 0..DIRTY_LIMIT + 2 {
            s.push(EffectData::new(None, 0));
        }
        assert_eq!(s.take_dirty(), None, "past the limit: all of them");
        assert_eq!(s.take_dirty(), Some(vec![]));
        let before = s.generation();
        let _ = (s[3].code, s.len(), s.iter().count(), s.get(1).is_some());
        assert_eq!(s.generation(), before, "reads are not writes");
        s[5].code = 1;
        s[2].code = 1;
        s[5].code = 2;
        s.get_mut(4).unwrap().code = 1;
        assert!(s.get_mut(9999).is_none());
        assert_ne!(s.generation(), before);
        assert_eq!(s.take_dirty(), Some(vec![2, 4, 5]));
        s[1].code = 1;
        s.touch();
        assert_eq!(s.take_dirty(), None);
        s.iter_mut().for_each(|e| e.code = 0);
        assert_eq!(s.take_dirty(), None);
        assert_eq!(s.take_dirty(), Some(vec![]));
    }
}
