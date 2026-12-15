//! The "can this card go there" checks: `EFFECT_CANNOT_TO_GRAVE/HAND/DECK/REMOVE`, card and player level.
//!
//! Upstream: `card::is_capable_send_to_grave`, `card::is_capable_send_to_hand`, `card::is_capable_send_to_deck`,
//! `card::is_capable_send_to_extra`, `card::is_removeable`, `field::is_player_can_send_to_grave`,
//! `field::is_player_can_send_to_hand`, `field::is_player_can_send_to_deck`, `field::is_player_can_remove`; the cost
//! variants are [`Duel::card_capable_cost_to`].

use crate::api::Duel;
use crate::card::CardId;
use crate::effects::CArg;
use crate::ids::EffectId;
use crate::types::constants as c;

/// The destination a restriction check is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Dest {
    Grave,
    Hand,
    Deck,
    Extra,
    Remove,
}

impl Duel {
    /// Upstream: `field::is_player_can_send_to_grave`, `field::is_player_can_send_to_hand`, `field::is_player_can_send_to_deck`
    /// and `field::is_player_can_remove`. Hand and Deck pass
    /// `(reason_effect, reason)` to the target function, Grave and Remove pass `(reason, reason_effect)`.
    pub(crate) fn player_can_send_to(
        &mut self,
        dest: Dest,
        player: u8,
        card: CardId,
        reason: u32,
        re: Option<EffectId>,
    ) -> bool {
        let code = match dest {
            Dest::Grave => c::EFFECT_CANNOT_TO_GRAVE,
            Dest::Hand => c::EFFECT_CANNOT_TO_HAND,
            Dest::Deck | Dest::Extra => c::EFFECT_CANNOT_TO_DECK,
            Dest::Remove => c::EFFECT_CANNOT_REMOVE,
        };
        for eff in self.filter_player_effect(player, code) {
            let target = self.effects[eff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let (a, b) = (CArg::Int(i64::from(reason)), CArg::Effect(re));
            let tail = if matches!(dest, Dest::Hand | Dest::Deck | Dest::Extra) {
                [b, a]
            } else {
                [a, b]
            };
            let args = [
                CArg::Effect(Some(eff)),
                CArg::Card(card),
                CArg::Int(i64::from(player)),
                tail[0],
                tail[1],
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        if dest == Dest::Hand {
            let ed = self.field.extra_deck_types();
            if self.cards[card.0 as usize].is_extra_deck_monster(ed)
                && !self.player_can_send_to(Dest::Deck, player, card, reason, re)
            {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::is_player_can_discard_hand`: `card` is in the hand and no `EFFECT_CANNOT_DISCARD_HAND` effect of
    /// `player` refuses it (an effect without a target function refuses everything).
    pub(crate) fn player_can_discard_hand(
        &mut self,
        player: u8,
        card: CardId,
        peffect: Option<EffectId>,
        reason: u32,
    ) -> bool {
        if u64::from(self.cards[card.0 as usize].location) != c::LOCATION_HAND {
            return false;
        }
        for peff in self.filter_player_effect(player, c::EFFECT_CANNOT_DISCARD_HAND) {
            let target = self.effects[peff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [
                CArg::Effect(Some(peff)),
                CArg::Card(card),
                CArg::Effect(peffect),
                CArg::Int(i64::from(reason)),
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::is_player_can_place_counter`: no `EFFECT_CANNOT_PLACE_COUNTER` effect of `player` refuses placing
    /// `count` counters of `countertype` on `card`.
    pub(crate) fn player_can_place_counter_on(
        &mut self,
        player: u8,
        card: CardId,
        countertype: u16,
        count: u16,
    ) -> bool {
        for peff in self.filter_player_effect(player, c::EFFECT_CANNOT_PLACE_COUNTER) {
            let target = self.effects[peff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [
                CArg::Effect(Some(peff)),
                CArg::Card(card),
                CArg::Int(i64::from(player)),
                CArg::Int(i64::from(countertype)),
                CArg::Int(i64::from(count)),
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        true
    }

    /// The card-level value-function loop shared by the `is_capable_send_to_*` family.
    fn card_cannot_effects_refuse(
        &mut self,
        card: CardId,
        code: u64,
        extra_first: Option<u32>,
        player: u8,
        reason: u32,
        re: Option<EffectId>,
    ) -> bool {
        for peff in self.card_filter_effect(card, code as u32, false) {
            if self.effects[peff.0 as usize].value == 0 {
                return true;
            }
            let mut args = vec![CArg::Card(card)];
            if let Some(pos) = extra_first {
                args.push(CArg::Int(i64::from(pos)));
            }
            args.extend([
                CArg::Int(i64::from(player)),
                CArg::Int(i64::from(reason)),
                CArg::Effect(re),
            ]);
            if self.effect_check_value_condition(peff, &args) {
                return true;
            }
        }
        false
    }

    /// Upstream: `card::is_capable_send_to_grave/hand/deck/extra`.
    pub(crate) fn card_capable_send_to(
        &mut self,
        dest: Dest,
        card: CardId,
        player: u8,
        reason: u32,
        re: Option<EffectId>,
    ) -> bool {
        let ed = self.field.extra_deck_types();
        let (extra_monster, status, loc, ctype) = {
            let k = &self.cards[card.0 as usize];
            (
                k.is_extra_deck_monster(ed),
                u64::from(k.status),
                u64::from(k.location),
                u64::from(k.data.card_type),
            )
        };
        match dest {
            Dest::Grave => {
                self.card_cannot_effects_refuse(
                    card,
                    c::EFFECT_CANNOT_TO_GRAVE,
                    None,
                    player,
                    reason,
                    re,
                ) == false
                    && self.player_can_send_to(Dest::Grave, player, card, reason, re)
            }
            Dest::Hand => {
                if status & c::STATUS_LEAVE_CONFIRMED != 0
                    || (loc == c::LOCATION_EXTRA && extra_monster)
                {
                    return false;
                }
                if self.card_cannot_effects_refuse(
                    card,
                    c::EFFECT_CANNOT_TO_HAND,
                    None,
                    player,
                    reason,
                    re,
                ) {
                    return false;
                }
                if extra_monster && !self.card_capable_send_to(Dest::Deck, card, player, reason, re)
                {
                    return false;
                }
                self.player_can_send_to(Dest::Hand, player, card, reason, re)
            }
            Dest::Deck => {
                if status & c::STATUS_LEAVE_CONFIRMED != 0
                    || (loc == c::LOCATION_EXTRA && extra_monster)
                {
                    return false;
                }
                !self.card_cannot_effects_refuse(
                    card,
                    c::EFFECT_CANNOT_TO_DECK,
                    None,
                    player,
                    reason,
                    re,
                ) && self.player_can_send_to(Dest::Deck, player, card, reason, re)
            }
            Dest::Extra => {
                if !extra_monster && ctype & c::TYPE_PENDULUM == 0 {
                    return false;
                }
                !self.card_cannot_effects_refuse(
                    card,
                    c::EFFECT_CANNOT_TO_DECK,
                    None,
                    player,
                    reason,
                    re,
                ) && self.player_can_send_to(Dest::Deck, player, card, reason, re)
            }
            Dest::Remove => unreachable!("removal goes through card_removeable"),
        }
    }

    /// Upstream: `card::is_removeable`.
    pub(crate) fn card_removeable(
        &mut self,
        card: CardId,
        player: u8,
        pos: u32,
        reason: u32,
        re: Option<EffectId>,
    ) -> bool {
        if !self.player_can_send_to(Dest::Remove, player, card, reason, re) {
            return false;
        }
        if self.cards[card.0 as usize].data.card_type & c::TYPE_TOKEN as u32 != 0
            && u64::from(pos) & c::POS_FACEDOWN != 0
        {
            return false;
        }
        !self.card_cannot_effects_refuse(
            card,
            c::EFFECT_CANNOT_REMOVE,
            Some(pos),
            player,
            reason,
            re,
        )
    }

    /// Upstream: `card::is_capable_cost_to_grave`, `card::is_capable_cost_to_hand`, `card::is_capable_cost_to_deck`,
    /// `card::is_capable_cost_to_extra` and `card::is_removeable_as_cost` (`dest` picks one; `pos` is read by the
    /// removal only): the send check with `REASON_COST` plus the leave-field and destination redirects that would
    /// change where the cost lands.
    pub(crate) fn card_capable_cost_to(
        &mut self,
        dest: Dest,
        card: CardId,
        player: u8,
        pos: u32,
        re: Option<EffectId>,
    ) -> bool {
        let ed = self.field.extra_deck_types();
        let (extra_monster, loc, ctype) = {
            let k = &self.cards[card.0 as usize];
            (
                k.is_extra_deck_monster(ed),
                u64::from(k.location),
                u64::from(k.data.card_type),
            )
        };
        let cost = c::REASON_COST as u32;
        let target = match dest {
            Dest::Grave => c::LOCATION_GRAVE,
            Dest::Hand => c::LOCATION_HAND,
            Dest::Deck => c::LOCATION_DECK,
            Dest::Extra => c::LOCATION_EXTRA,
            Dest::Remove => c::LOCATION_REMOVED,
        };
        match dest {
            Dest::Grave => {
                if ctype & c::TYPE_TOKEN != 0 {
                    return false;
                }
                if ctype & c::TYPE_PENDULUM != 0
                    && loc & c::LOCATION_ONFIELD != 0
                    && self.card_capable_send_to(Dest::Extra, card, player, cost, re)
                {
                    return false;
                }
                if loc == c::LOCATION_GRAVE {
                    return false;
                }
                if self
                    .card_is_affected_by_effect(card, c::EFFECT_CANNOT_USE_AS_COST as u32)
                    .is_some()
                    || self
                        .card_is_affected_by_effect(card, c::EFFECT_CANNOT_TO_GRAVE_AS_COST as u32)
                        .is_some()
                {
                    return false;
                }
                if !self.card_capable_send_to(Dest::Grave, card, player, cost, re) {
                    return false;
                }
            }
            Dest::Hand | Dest::Deck => {
                if ctype & c::TYPE_TOKEN != 0 || extra_monster || loc == target {
                    return false;
                }
                if self
                    .card_is_affected_by_effect(card, c::EFFECT_CANNOT_USE_AS_COST as u32)
                    .is_some()
                    || !self.card_capable_send_to(dest, card, player, cost, re)
                {
                    return false;
                }
            }
            Dest::Extra => {
                if !extra_monster || loc == target {
                    return false;
                }
                // upstream asks `is_capable_send_to_deck` here
                if self
                    .card_is_affected_by_effect(card, c::EFFECT_CANNOT_USE_AS_COST as u32)
                    .is_some()
                    || !self.card_capable_send_to(Dest::Deck, card, player, cost, re)
                {
                    return false;
                }
            }
            Dest::Remove => {
                if loc == c::LOCATION_REMOVED
                    || self
                        .card_is_affected_by_effect(card, c::EFFECT_CANNOT_USE_AS_COST as u32)
                        .is_some()
                    || !self.card_removeable(card, player, pos, cost, re)
                {
                    return false;
                }
            }
        }
        let saved = self.cards[card.0 as usize].sendto;
        self.cards[card.0 as usize].sendto.location = target as u8;
        let mut dest_loc = target;
        let mut redirchk = false;
        let mut redirect = if loc & c::LOCATION_ONFIELD != 0 {
            self.card_leave_field_redirect(card, cost) & 0xffff
        } else {
            0
        };
        if redirect != 0 {
            redirchk = true;
            dest_loc = redirect;
        }
        redirect = self.card_destination_redirect(card, dest_loc, cost) & 0xffff;
        if redirect != 0 {
            redirchk = true;
            dest_loc = redirect;
        }
        self.cards[card.0 as usize].sendto = saved;
        !(dest_loc != target
            || (dest == Dest::Remove && redirchk && u64::from(pos) & c::POS_FACEDOWN != 0))
    }

    /// The check `SendTo` (step 0) and `Destroy` (step 4) make for a destination.
    pub(crate) fn card_can_go_to(
        &mut self,
        dest_loc: u64,
        card: CardId,
        player: u8,
        reason: u32,
        re: Option<EffectId>,
    ) -> bool {
        match dest_loc {
            c::LOCATION_HAND => self.card_capable_send_to(Dest::Hand, card, player, reason, re),
            c::LOCATION_DECK => self.card_capable_send_to(Dest::Deck, card, player, reason, re),
            c::LOCATION_EXTRA => self.card_capable_send_to(Dest::Extra, card, player, reason, re),
            c::LOCATION_GRAVE => self.card_capable_send_to(Dest::Grave, card, player, reason, re),
            c::LOCATION_REMOVED => {
                let pos = self.cards[card.0 as usize].sendto.position;
                self.card_removeable(card, player, pos, reason, re)
            }
            _ => true,
        }
    }
}
