//! Fork extension (md A17, A18): the place mask of a card's idle command before the command is chosen: a hand card's,
//! and an Extra Deck card's Special Summon by procedure.
//!
//! The md client lights, while a hand card is dragged, the zones its command can use
//! (`CommandZoneIconController.ActivateCommandAvailableZone`, `Engine.GetPosMaskOfThisHand`). The engine knows them only
//! at `move_to_field`'s place step, after the command; this query walks the command's own path up to that step with the
//! same functions it calls (procedure and count choices, Tributes, the activation's zone and location) and computes the
//! step's flag with [`Duel::place_zone_count`] / [`Duel::pzone_place_flag`] / [`super::ops::encode_place_flag`]. It
//! changes no duel state (the Tribute weights `get_summon_release_list` writes are put back) and writes no message.

use super::Unit;
use crate::api::{Duel, HandPlace, HandPlaceKind};
use crate::card::CardId;
use crate::field::{HAND, MZONE, SZONE};
use crate::ids::EffectId;
use crate::types::constants as c;
use crate::types::Player;
use crate::zones::{LOCATION_REASON_SET, LOCATION_REASON_SPSUMMON, LOCATION_REASON_SUMMON};

/// The idle command kinds (`MSG_SELECT_IDLECMD` response, low 16 bits).
const CMD_SUMMON: u32 = 0;
const CMD_SPSUMMON: u32 = 1;
const CMD_MSET: u32 = 3;
const CMD_SSET: u32 = 4;
const CMD_ACTIVATE: u32 = 5;
/// The activation's kind in a `MSG_SELECT_BATTLECMD` response.
const BATTLE_CMD_ACTIVATE: u32 = 0;

/// One way the command can reach the place step.
struct PathPlace {
    flag: u32,
    kind: HandPlaceKind,
}

impl Duel {
    /// See [`Duel::query_hand_place`].
    pub(crate) fn hand_place(&mut self, team: u8, response: i32) -> Option<HandPlace> {
        let player = Player::from_id(team)?;
        if self.error.is_some() {
            return None;
        }
        let (t, sel) = ((response & 0xffff) as u32, (response >> 16) as u32 as usize);
        let t = match self.proc.units.front().map(|f| &f.unit) {
            Some(Unit::SelectIdleCmd { player: p }) if *p == player => t,
            // the battle command's activation: the same list, the same `AddChain`
            Some(Unit::SelectBattleCmd { player: p })
                if *p == player && t == BATTLE_CMD_ACTIVATE =>
            {
                CMD_ACTIVATE
            }
            _ => return None,
        };
        let saved: Vec<u32> = self.cards.iter().map(|k| k.release_param).collect();
        let out = match t {
            CMD_SUMMON | CMD_MSET => {
                let list = if t == CMD_SUMMON {
                    &self.core.summoning.summonable
                } else {
                    &self.core.summoning.msetable
                };
                let target = *list.get(sel)?;
                self.in_hand(target, player)
                    .then(|| self.summon_place(target, player, t == CMD_MSET))
                    .flatten()
            }
            CMD_SSET => {
                let target = *self.core.summoning.ssetable.get(sel)?;
                self.in_hand(target, player)
                    .then(|| self.sset_place(target, player))
                    .flatten()
            }
            CMD_SPSUMMON => {
                let target = *self.core.summoning.spsummonable.get(sel)?;
                (self.in_hand(target, player) || self.in_extra(target, player))
                    .then(|| self.spsummon_place(target, player))
                    .flatten()
            }
            CMD_ACTIVATE => {
                let e = self.core.chains.select_chains.get(sel)?.triggering_effect;
                self.activate_place(e, player)
            }
            _ => None,
        };
        for (k, v) in self.cards.iter_mut().zip(saved) {
            k.release_param = v;
        }
        out
    }

    fn in_hand(&self, target: CardId, player: Player) -> bool {
        let k = &self.cards[target.0 as usize];
        k.location == HAND && k.controller == Some(player)
    }

    fn in_extra(&self, target: CardId, player: Player) -> bool {
        let k = &self.cards[target.0 as usize];
        u64::from(k.location) == c::LOCATION_EXTRA && k.controller == Some(player)
    }

    /// The place step's flag for `target` as `move_to_field` would compute it now, or `None` where the step makes no
    /// prompt. `count_free`: the flag even when no zone is usable now (a Tribute path frees zones first).
    #[allow(clippy::too_many_arguments)]
    fn place_now(
        &mut self,
        target: CardId,
        move_player: Player,
        player: Player,
        location: u8,
        zone: u32,
        location_reason: u32,
        pzone: bool,
        rule: bool,
        freed: u32,
    ) -> Option<PathPlace> {
        let k = &self.cards[target.0 as usize];
        let is_field_spell = u64::from(k.data.card_type) & c::TYPE_FIELD != 0
            && u64::from(k.data.card_type) & (c::TYPE_SPELL | c::TYPE_TRAP) != 0;
        if location == SZONE && zone == 1 << 5 && is_field_spell {
            // the Field Zone is fixed: no prompt (an old Field Spell is sent away first)
            return Some(PathPlace {
                // not `encode_place_flag`: a prompt never offers the Field Zone, its encoding always closes bit 13
                flag: !(1u32 << (8 + 5)),
                kind: HandPlaceKind::Fixed,
            });
        }
        if pzone
            && location == SZONE
            && self.cards[target.0 as usize].is_pendulum()
            && self.field.is_flag(c::DUEL_PZONE)
        {
            return self
                .pzone_place_flag(player, move_player, zone)
                .map(|flag| PathPlace {
                    flag,
                    kind: HandPlaceKind::Exact,
                });
        }
        let (count, mut flag) = self.place_zone_count(
            target,
            move_player,
            player,
            location,
            zone,
            location_reason,
            rule,
        );
        // a Tribute path: the zones its Tributes may free (only those the command's zone allows)
        flag &= !(freed & zone & 0x7f);
        let count = count + (freed & zone & 0x7f).count_ones() as i32;
        if count <= 0 || !flag == 0 {
            return None;
        }
        if (location_reason == LOCATION_REASON_SUMMON
            || location_reason == LOCATION_REASON_SPSUMMON
            || location_reason == LOCATION_REASON_SET)
            && !self
                .filter_player_effect(move_player.id(), c::EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE)
                .is_empty()
        {
            // the rival may be handed the pick (the effect's condition runs at the step)
            return None;
        }
        Some(PathPlace {
            flag: super::ops::encode_place_flag(flag, location, move_player == player),
            kind: if freed == 0 {
                HandPlaceKind::Exact
            } else {
                HandPlaceKind::Superset
            },
        })
    }

    /// Any of `code`'s effects on `target` runs an operation before the place step.
    fn cost_operations(&mut self, target: CardId, code: u64) -> bool {
        self.card_filter_effect(target, code as u32, true)
            .into_iter()
            .any(|e| self.effects[e.0 as usize].operation != 0)
    }

    /// Normal Summon (`SummonRule`) or Set (`MonsterSet`) of a hand card, `zone` 0x1f as the idle command passes.
    fn summon_place(&mut self, target: CardId, player: Player, set: bool) -> Option<HandPlace> {
        let zone0 = 0x1fu32;
        let (res, eset) = if set {
            self.card_filter_set_procedure(target, player, false, 0, zone0)
        } else {
            self.card_filter_summon_procedure(target, player, false, 0, zone0)
        };
        if res == -2 {
            return None;
        }
        let mut procs: Vec<Option<EffectId>> = Vec::new();
        if res > 0 {
            procs.push(None);
        }
        procs.extend(eset.into_iter().map(Some));
        let costs = self.cost_operations(
            target,
            if set {
                c::EFFECT_MSET_COST
            } else {
                c::EFFECT_SUMMON_COST
            },
        );
        let extra_code = if set {
            c::EFFECT_EXTRA_SET_COUNT
        } else {
            c::EFFECT_EXTRA_SUMMON_COUNT
        };
        let reason = if set {
            LOCATION_REASON_SET
        } else {
            LOCATION_REASON_SUMMON
        };
        let pos = if set {
            c::POS_FACEDOWN_DEFENSE
        } else {
            c::POS_FACEUP
        } as u32;
        let mut paths = Vec::new();
        for proc in procs {
            let extras = self.card_filter_effect(target, extra_code as u32, true);
            let choices =
                self.summon_count_choices(target, player, false, proc, extras, zone0, 0, set);
            for extra in choices {
                let (mut zone, mut releasable) = (zone0, 0xff_00ffu32);
                let mut runs_code = costs;
                if let Some(pe) = extra {
                    let (_, mut new_zone, rel) = self.extra_summon_params(pe, target, 0x1f_001f);
                    releasable = rel;
                    if let Some(pr) = proc {
                        let d = &self.effects[pr.0 as usize];
                        if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0
                        {
                            new_zone = (new_zone >> 16) | (new_zone & 0xffff_0000);
                        }
                    }
                    zone &= new_zone;
                    // the additional summon's own operation runs before the place step
                    runs_code |= self.effects[pe.0 as usize].operation != 0;
                }
                let mut targetplayer = player;
                let mut freed = 0u32;
                if let Some(pr) = proc {
                    let d = &self.effects[pr.0 as usize];
                    if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0 {
                        targetplayer = player.opponent();
                    }
                    runs_code |= d.target != 0 || d.operation != 0;
                } else {
                    let (_, mut max) = if set {
                        self.set_tribute_count(target)
                    } else {
                        self.tribute_count(target)
                    };
                    if !self.player_can_summon_card(
                        0x0100_0000,
                        player.id(),
                        target,
                        player.id(),
                        set,
                    ) {
                        max = 0;
                    }
                    if max > 0 {
                        // every Monster Zone of the summoning player a Tribute candidate stands in may be freed
                        let l = self.get_summon_release_list(target, None, false, releasable, pos);
                        for id in l.release.iter().chain(&l.ex_list).chain(&l.oneof) {
                            let k = &self.cards[id.0 as usize];
                            if k.location == MZONE && k.controller == Some(targetplayer) {
                                freed |= 1 << k.sequence;
                            }
                        }
                    }
                }
                let mut place = self.place_now(
                    target,
                    player,
                    targetplayer,
                    MZONE,
                    zone,
                    reason,
                    false,
                    false,
                    freed,
                )?;
                if runs_code {
                    place.kind = HandPlaceKind::Current;
                }
                paths.push(place);
            }
        }
        combine(paths)
    }

    /// Spell / Trap Set (`SpellSet`): zone 0xff, the Field Zone for a Field Spell.
    fn sset_place(&mut self, target: CardId, player: Player) -> Option<HandPlace> {
        let is_field = u64::from(self.cards[target.0 as usize].data.card_type) & c::TYPE_FIELD != 0;
        let costs = self.cost_operations(target, c::EFFECT_SSET_COST);
        let zone = if is_field { 1 << 5 } else { 0xff };
        let mut place = self.place_now(target, player, player, SZONE, zone, 0, false, false, 0)?;
        if costs {
            place.kind = HandPlaceKind::Current;
        }
        combine(vec![place])
    }

    /// Special Summon by a procedure (`SpSummonRule`) of a hand or Extra Deck card: the procedure's zone value, a rule
    /// summon. From the Extra Deck the zones are those open to it now (the Extra Monster Zone rule is
    /// `useable_count_fromex`'s); its materials' zones are not counted, so with none open there is no answer.
    fn spsummon_place(&mut self, target: CardId, player: Player) -> Option<HandPlace> {
        let saved = (
            self.core.selection.must_use_mats,
            self.core.selection.only_use_mats,
            self.core.selection.forced_summon_minc,
            self.core.selection.forced_summon_maxc,
        );
        let mut eset = self.card_filter_spsummon_procedure(target, player.id(), 0);
        eset.extend(self.card_filter_spsummon_procedure_g(target, player.id()));
        (
            self.core.selection.must_use_mats,
            self.core.selection.only_use_mats,
            self.core.selection.forced_summon_minc,
            self.core.selection.forced_summon_maxc,
        ) = saved;
        if eset.is_empty() {
            return None;
        }
        let costs = self.cost_operations(target, c::EFFECT_SPSUMMON_COST);
        let from_extra = self.in_extra(target, player);
        let mut paths = Vec::new();
        for proc in eset {
            let d = &self.effects[proc.0 as usize];
            if u64::from(d.code) == c::EFFECT_SPSUMMON_PROC_G {
                return None;
            }
            let runs_code = costs || d.target != 0 || d.operation != 0;
            let targetplayer =
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 && d.o_range != 0 {
                    player.opponent()
                } else {
                    player
                };
            let retval = self.effect_get_values(proc, Some(target), &[]);
            let zone = retval.get(1).map_or(0xff, |&v| v as u32);
            let mut at = |freed| {
                self.place_now(
                    target,
                    player,
                    targetplayer,
                    MZONE,
                    zone,
                    LOCATION_REASON_SPSUMMON,
                    false,
                    true,
                    freed,
                )
            };
            let place = match at(0) {
                Some(mut place) => {
                    if runs_code {
                        place.kind = HandPlaceKind::Current;
                    }
                    place
                }
                // Materials leave first; which ones is the procedure's choice.
                None if from_extra => return None,
                // No zone is usable now, yet the command is offered: the procedure's script makes a monster leave
                // first (it Tributes, as Lava Golem). Which ones is decided inside it, so every occupied Main Monster
                // Zone of that player is offered.
                None => {
                    let freed = self.field.players[usize::from(targetplayer.id())]
                        .mzone
                        .iter()
                        .take(5)
                        .enumerate()
                        .filter(|(_, id)| id.is_some())
                        .fold(0u32, |m, (seq, _)| m | 1 << seq);
                    self.place_now(
                        target,
                        player,
                        targetplayer,
                        MZONE,
                        zone,
                        LOCATION_REASON_SPSUMMON,
                        false,
                        true,
                        freed,
                    )?
                }
            };
            paths.push(place);
        }
        combine(paths)
    }

    /// Activation of a hand card (`AddChain`'s move of an `EFFECT_TYPE_ACTIVATE` effect).
    fn activate_place(&mut self, e: EffectId, player: Player) -> Option<HandPlace> {
        if u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE == 0 {
            return None;
        }
        let handler = self.effect_get_handler(e)?;
        if !self.in_hand(handler, player) {
            return None;
        }
        let htype = u64::from(self.cards[handler.0 as usize].data.card_type);
        // operations that may run before the move: an out-of-place allowance (a Trap from the hand) and
        // `EFFECT_ACTIVATE_COST`
        let mut runs_code = htype & c::TYPE_TRAP != 0
            || self
                .filter_player_effect(player.id(), c::EFFECT_ACTIVATE_COST)
                .into_iter()
                .any(|pe| self.effects[pe.0 as usize].operation != 0);
        let mut zone = 0xffu32;
        if htype & (c::TYPE_FIELD | c::TYPE_PENDULUM) == 0
            && self.effects[e.0 as usize].flag[0] & crate::chain::eflag::LIMIT_ZONE != 0
        {
            let evt = crate::chain::TEvent {
                event_code: self.effects[e.0 as usize].code,
                event_player: crate::chain::PLAYER_NONE,
                reason_player: crate::chain::PLAYER_NONE,
                ..Default::default()
            };
            zone = self.effect_limit_zone(e, player.id(), &evt);
            if zone == 0 {
                return None;
            }
        }
        let mut dest = c::LOCATION_SZONE;
        if self.effects[e.0 as usize].flag[1] & crate::chain::eflag::FLAG2_FORCE_ACTIVATE_LOCATION
            != 0
        {
            let value = self.effect_get_value(e, None, &[]);
            if value == 0 {
                return None;
            }
            dest = u64::from(value as u32);
            runs_code = true;
        } else if htype & c::TYPE_PENDULUM != 0 {
            dest = c::LOCATION_PZONE;
        } else if htype & c::TYPE_FIELD != 0 {
            dest = c::LOCATION_FZONE;
        }
        let (location, zone, pzone) = super::ops::symbolic_destination(dest, zone)?;
        let mut place =
            self.place_now(handler, player, player, location, zone, 0, pzone, false, 0)?;
        if runs_code && place.kind != HandPlaceKind::Fixed {
            place.kind = HandPlaceKind::Current;
        }
        combine(vec![place])
    }
}

/// The paths' zones together: a zone is offered when any path offers it. One flag for every path is that path's kind;
/// paths that differ make a [`HandPlaceKind::Superset`] (unless one of them is [`HandPlaceKind::Current`]).
fn combine(paths: Vec<PathPlace>) -> Option<HandPlace> {
    let first = paths.first()?;
    let mut flag = first.flag;
    let mut kind = first.kind;
    for p in &paths[1..] {
        if p.flag != flag && kind != HandPlaceKind::Current {
            kind = HandPlaceKind::Superset;
        }
        flag &= p.flag;
        kind = kind.max(p.kind);
    }
    Some(HandPlace { flag, kind })
}
