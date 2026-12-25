//! Public API: `Host`, `DuelBuilder`, `Duel`.
//!
//! The engine behind `Duel::advance` is not ported yet; the API shape and
//! its validation are, so a consumer can already be written against it.

use crate::card::{Card, CardId};
use crate::field::{self, Field, PlayerField};
use crate::message::Message;
use crate::processor::emit;
use crate::rng::Xoshiro256StarStar;
use crate::types::constants as c;
use crate::types::{Location, Player, Position};
use crate::wire::Writer;
use std::borrow::Cow;

/// Static data for one card, as supplied by the host's card database.
///
/// Upstream: `OCG_CardData`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardData {
    /// Card code (passcode).
    pub code: u32,
    /// Alias code, or 0.
    pub alias: u32,
    /// Archetype setcodes.
    pub setcodes: Vec<u16>,
    /// Type bits.
    pub card_type: u32,
    /// Level, rank or link rating.
    pub level: u32,
    /// Attribute bits.
    pub attribute: u32,
    /// Race bits.
    pub race: u64,
    /// ATK.
    pub attack: i32,
    /// DEF.
    pub defense: i32,
    /// Left pendulum scale.
    pub left_scale: u32,
    /// Right pendulum scale.
    pub right_scale: u32,
    /// Link markers.
    pub link_marker: u32,
}

/// Whether `data` passes an announce-card opcode list (upstream `is_declarable`), for hosts that
/// choose a declaration themselves.
#[must_use]
pub fn is_declarable(data: &CardData, opcodes: &[u64]) -> bool {
    crate::processor::is_declarable_card(data, opcodes)
}

/// Kind of a host log line. Upstream: `OCG_LogTypes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// Engine error.
    Error,
    /// Emitted by a card script.
    FromScript,
    /// Debug output.
    Debug,
}

/// Services the host provides to the core. Replaces the three C callbacks.
pub trait Host {
    /// Card database lookup. `None` is treated like a card with no data.
    fn card_data(&mut self, code: u32) -> Option<CardData>;
    /// Script source by name (`utility.lua`, `c123.lua`, ...); `None` if absent.
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>>;
    /// Receives log lines. Ignored by default.
    fn log(&mut self, _kind: LogKind, _message: &str) {}
}

/// Life points and draw settings for one player. Upstream: `OCG_Player`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerConfig {
    /// Starting life points.
    pub life_points: u32,
    /// Cards drawn at duel start.
    pub starting_draw: u32,
    /// Cards drawn per turn.
    pub draw_per_turn: u32,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            life_points: 8000,
            starting_draw: 5,
            draw_per_turn: 1,
        }
    }
}

/// A card to place at duel creation. Upstream: `OCG_NewCardInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewCard {
    /// Team (0 or 1) the card belongs to (its owner).
    pub team: Player,
    /// Index of the original owner within a team (tag / relay); 0 for a normal duel.
    pub duelist: u8,
    /// Current controller.
    pub controller: Player,
    /// Card code.
    pub code: u32,
    /// Starting location.
    pub location: Location,
    /// Sequence within the location.
    pub sequence: u32,
    /// Starting position.
    pub position: Position,
}

/// Why a duel could not be built. Upstream: `OCG_DuelCreationStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// All four seed words were zero.
    #[error("the RNG seed must not be all zero")]
    NullSeed,
    /// The card's script exists, so it may register effects; effects are not ported yet.
    #[error("card {0} has a script; effects are not supported yet")]
    ScriptedCard(u32),
    /// A feature of the C++ core that is not ported yet.
    #[error("not supported yet: {0}")]
    Unsupported(&'static str),
}

/// Which of a monster's two values a [`StatChange`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatKind {
    /// Attack (`get_attack`).
    Attack,
    /// Defense (`get_defense`).
    Defense,
}

/// A change of a Monster Zone card's ATK or DEF seen between two messages (fork extension: `OCG_StatChangeHandler`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatChange {
    /// 0-based ordinal, over the whole duel, of the message created next: the change happened before it.
    pub msg_serial: u32,
    /// The controller (0 or 1).
    pub controller: u8,
    /// Always the Monster Zone (`LOCATION_MZONE`).
    pub location: u32,
    /// Monster Zone index (0 to 6).
    pub sequence: u32,
    /// The card's code.
    pub code: u32,
    /// ATK or DEF.
    pub kind: StatKind,
    /// The last reported value.
    pub old_value: i32,
    /// The value now.
    pub new_value: i32,
}

/// Receives [`StatChange`]s. See [`Duel::set_stat_change_handler`].
pub type StatChangeHandler = Box<dyn FnMut(&StatChange)>;

/// The Monster or Spell & Trap Zones of a team as they are at a message boundary (fork extension, md A11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardState {
    /// As [`StatChange::msg_serial`]: the state held before this message.
    pub msg_serial: u32,
    /// The team (0 or 1).
    pub team: u8,
    /// `LOCATION_MZONE` or `LOCATION_SZONE`.
    pub location: u32,
    /// The [`Duel::query_location`] bytes of the location with the handler's flags.
    pub data: Vec<u8>,
}

/// Receives [`CardState`]s. See [`Duel::set_card_state_handler`].
pub type CardStateHandler = Box<dyn FnMut(&CardState)>;

/// The host's card state subscription: the query flags, the handler and the bytes last reported per team and zone kind.
pub(crate) struct CardStateHook {
    flags: u32,
    handler: CardStateHandler,
    seen: [[Vec<u8>; 2]; 2],
}

/// A card's effect on a player that is active now (fork extension, md client's attached effect list:
/// [`Duel::query_player_effects`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerEffect {
    /// The code of the card the effect belongs to.
    pub code: u32,
    /// The player whose effect it is: who registered it, or the controller of the card that has it.
    pub owner: u8,
    /// The player it applies to (one entry per affected player).
    pub affects: u8,
}

/// The bits of `QUERY_EFFECT_FLAGS` (fork extension, md A9): the md client's card info status icons
/// (`CardInfoBase.InitStatueIconTable`), each named after its text. See `Duel::query_effect_flags`.
pub mod card_flags {
    /// "The effect is negated, or the effect cannot be activated for some duration."
    pub const NEGATED: u32 = 0x40;
    /// "Monster was not Special Summoned correctly."
    pub const CANNOT_REVIVE: u32 = 0x80;
    /// "Card became a Fusion Material."
    pub const FUSION_MATERIAL: u32 = 0x100;
    /// "Cannot attack."
    pub const CANNOT_ATTACK: u32 = 0x200;
    /// "Card was temporarily Banished."
    pub const TEMPORARY_BANISH: u32 = 0x400;
    /// "Hand is disclosed."
    pub const HAND_OPEN: u32 = 0x800;
    /// "Card became a Synchro Material."
    pub const SYNCHRO_MATERIAL: u32 = 0x2000;
    /// "Destroyed in Battle."
    pub const BY_BATTLE: u32 = 0x4000;
}

/// How the flag of a [`HandPlace`] relates to the `MSG_SELECT_PLACE` the command leads to (fork extension, md A17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum HandPlaceKind {
    /// The flag of the `MSG_SELECT_PLACE` the command leads to: no choice and no script runs before its place step.
    Exact = 0,
    /// No prompt: the card goes to the one zone left clear (a Field Spell to the Field Zone).
    Fixed = 1,
    /// Every zone the prompt can offer is clear, and more may be: the zones a Tribute candidate stands in (cleared
    /// whether or not it is chosen), or several ways (procedures, additional summons) offering different zones.
    Superset = 2,
    /// The flag from the field as it is now; a script (a summon procedure's target or operation, a cost effect, an
    /// additional summon's operation, an activation allowance) runs before the place step and may change it.
    Current = 3,
}

/// The place mask of a hand card's idle command (fork extension, md A17: [`Duel::query_hand_place`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandPlace {
    /// Encoded as `MSG_SELECT_PLACE`'s flag: set bits cannot be chosen; the chooser's Monster Zones in bits 0..6,
    /// Spell & Trap Zones in 8..15 (Field Zone 13), the other player's from bit 16.
    pub flag: u32,
    /// How [`Self::flag`] relates to the prompt.
    pub kind: HandPlaceKind,
}

/// What one player may do now (fork extension, the player query: [`Duel::query_player`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerQuery {
    /// No effect forbids the player to Normal Summon (`Duel.IsPlayerCanSummon(p)`).
    pub can_summon: bool,
    /// No effect forbids the player to Set a monster (`Duel.CanPlayerSetMonster(p)`).
    pub can_set: bool,
    /// No effect forbids the player to Special Summon, and a Special Summon count limit leaves at least one
    /// (`Duel.IsPlayerCanSpecialSummon(p)`).
    pub can_special_summon: bool,
    /// Normal Summons / Sets left this turn: the summon count limit less the turn's count.
    pub summons_left: u32,
    /// The additional Normal Summon an `EFFECT_EXTRA_SUMMON_COUNT` grants (fork extension, md): 1 while the player
    /// has not used this turn's additional summon (`extra_summon`) and a card in their hand or Monster Zone is
    /// affected by such an effect, else 0. Not counted in [`Self::summons_left`].
    pub extra_summons: u32,
}

/// Creates a [`Duel`].
pub struct DuelBuilder {
    pub(crate) host: Box<dyn Host>,
    seed: [u64; 4],
    flags: u64,
    players: [PlayerConfig; 2],
    cards: Vec<NewCard>,
}

impl DuelBuilder {
    /// Starts a builder with default player settings.
    pub fn new(host: impl Host + 'static) -> Self {
        let host: Box<dyn Host> = Box::new(host);
        Self {
            host,
            seed: [0; 4],
            flags: 0,
            players: [PlayerConfig::default(); 2],
            cards: Vec::new(),
        }
    }
    /// Sets the RNG seed (required, not all zero).
    #[must_use]
    pub fn seed(mut self, seed: [u64; 4]) -> Self {
        self.seed = seed;
        self
    }
    /// Sets the `DUEL_*` rule flags.
    #[must_use]
    pub fn flags(mut self, flags: u64) -> Self {
        self.flags = flags;
        self
    }
    /// Sets one player's configuration.
    #[must_use]
    pub fn player(mut self, who: Player, config: PlayerConfig) -> Self {
        self.players[usize::from(who.id())] = config;
        self
    }
    /// Adds a card to the starting position.
    #[must_use]
    pub fn card(mut self, card: NewCard) -> Self {
        self.cards.push(card);
        self
    }
    /// Validates the configuration and creates the duel, placing the cards in the order added.
    ///
    /// # Errors
    /// [`BuildError::NullSeed`] if the seed is all zero (as `OCG_CreateDuel` rejects it), or any
    /// error from [`Duel::new_card`].
    pub fn build(self) -> Result<Duel, BuildError> {
        if self.seed == [0; 4] {
            return Err(BuildError::NullSeed);
        }
        let mut lua = crate::script::lua::State::new();
        lua.install_object_tables();
        crate::script::debug::register(&mut lua);
        crate::script::group::register(&mut lua);
        crate::script::duel::register(&mut lua);
        crate::script::effect::register(&mut lua);
        crate::script::card::register(&mut lua);
        crate::script::install_unported_stubs(&mut lua);
        let lua_ref = lua.handle();
        let mut duel = Duel {
            host: self.host,
            rng: Xoshiro256StarStar::new(self.seed),
            players: self.players,
            cards: Vec::new(),
            field: Field {
                players: [
                    PlayerField::new(self.players[0].life_points),
                    PlayerField::new(self.players[1].life_points),
                ],
                options: self.flags,
                field_id: 1,
                turn_id: 0,
                effects: crate::effects::FieldEffects::default(),
            },
            started: false,
            pending_prompt: None,
            error: None,
            record: crate::record::DuelRecord {
                seed: self.seed,
                flags: self.flags,
                players: self.players,
                inputs: Vec::new(),
            },
            pending_request: None,
            last_request: None,
            proc: crate::processor::Processor::default(),
            infos: crate::processor::Infos::default(),
            core: crate::processor::Core::new(),
            events: crate::chain::EventQueues::default(),
            unported_calls: Vec::new(),
            out: Vec::new(),
            out_generated: 0,
            msg_serial: 0,
            stat_handler: None,
            state_hook: None,
            in_stat_report: false,
            returns: Vec::new(),
            return_cards: crate::processor::ReturnCards::default(),
            lua: Some(lua),
            lua_ref,
            groups: crate::script::GroupStore::default(),
            effects: crate::effects::EffectStore::default(),
            gate_sig: Vec::new(),
            gate_gen: u64::MAX,
            overlay_holders: Vec::new(),
            ran_since_input: false,
        };
        for card in self.cards {
            duel.new_card(card)?;
        }
        Ok(duel)
    }
}

/// Why a duel cannot go on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DuelError {
    /// The duel reached a rule, effect shape or script function the engine does not model. Continuing would diverge from
    /// the real rules, so the duel stops. The text says what.
    #[error("{0}")]
    Unsupported(String),
}

/// What a call to [`Duel::advance`] produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Messages to deliver; call `advance` again.
    Messages(Vec<Message>),
    /// The duel needs a response from this player before it can continue.
    Awaiting(Player),
    /// The duel is over.
    Finished,
}

/// A running duel.
pub struct Duel {
    pub(crate) host: Box<dyn Host>,
    pub(crate) rng: Xoshiro256StarStar,
    pub(crate) players: [PlayerConfig; 2],
    pub(crate) cards: Vec<Card>,
    pub(crate) field: Field,
    pub(crate) started: bool,
    /// A prompt whose messages were returned by the previous `advance`.
    pending_prompt: Option<Player>,
    /// Why the duel stopped (it is poisoned from then on).
    pub(crate) error: Option<DuelError>,
    /// The calls that made this duel (see [`crate::record`]).
    pub(crate) record: crate::record::DuelRecord,
    /// The typed request `next` returned, until a response (typed or raw) is given or the processor runs on.
    pub(crate) pending_request: Option<crate::protocol::Request>,
    /// The last request `next` returned, kept after it is answered: a `Retry` repeats it.
    pub(crate) last_request: Option<crate::protocol::Request>,
    pub(crate) proc: crate::processor::Processor,
    pub(crate) infos: crate::processor::Infos,
    pub(crate) core: crate::processor::Core,
    /// The event queues. Upstream: the `event_list`s of `core`.
    pub(crate) events: crate::chain::EventQueues,
    /// Upstream script functions a script called that are not ported; the duel stops on them.
    pub(crate) unported_calls: Vec<String>,
    /// Framed messages not yet taken. Upstream: `duel::buff`.
    pub(crate) out: Vec<u8>,
    /// How much of `out` an earlier `process` call generated: upstream's `buff`, cleared when the next
    /// `process` starts, while messages queued since (card creation, script calls) survive.
    pub(crate) out_generated: usize,
    /// Upstream (fork): `duel::message_serial`, the number of messages created so far.
    pub(crate) msg_serial: u32,
    /// Upstream (fork): `duel::stat_change_callback`.
    pub(crate) stat_handler: Option<StatChangeHandler>,
    /// Fork extension, md A11: the card state subscription.
    pub(crate) state_hook: Option<CardStateHook>,
    /// Upstream (fork): `duel::in_stat_report`.
    pub(crate) in_stat_report: bool,
    /// The latest response. Upstream: `field::returns`.
    pub(crate) returns: Vec<u8>,
    /// Upstream: `field::return_cards`.
    pub(crate) return_cards: crate::processor::ReturnCards,
    /// The script interpreter. Upstream: `duel::lua`.
    pub(crate) lua: Option<crate::script::lua::State>,
    /// Valid for the duel's whole life; usable while `lua` is taken out.
    pub(crate) lua_ref: crate::script::lua::LuaRef,
    /// Script groups by id. Upstream: `duel::groups`.
    pub(crate) groups: crate::script::GroupStore,
    /// Script effects by id. Upstream: `duel::effects`.
    pub(crate) effects: crate::effects::EffectStore,
    /// Per effect, the `GateSig` last verified by `process`.
    pub(crate) gate_sig: Vec<crate::processor::GateSig>,
    /// The `EffectStore` generation `gate_sig` was last brought up to date at; `process` skips the gate scan while it is unchanged.
    pub(crate) gate_gen: u64,
    /// Set once any card has held an overlay material (`card_xyz_add`); until then `sync_overlay_locs` has nothing to do.
    pub(crate) overlay_holders: Vec<CardId>,
    /// The processor ran after the last recorded call.
    pub(crate) ran_since_input: bool,
}

impl Duel {
    pub(crate) fn log_from_script(&mut self, message: &str) {
        self.host.log(LogKind::FromScript, message);
    }

    pub(crate) fn log_debug(&mut self, message: &str) {
        self.host.log(LogKind::Debug, message);
    }

    pub(crate) fn log_error(&mut self, message: &str) {
        self.host.log(LogKind::Error, message);
    }

    pub(crate) fn script_source(&mut self, name: &str) -> Option<Vec<u8>> {
        self.host.load_script(name).map(Cow::into_owned)
    }

    pub(crate) fn new_group(&mut self, cards: Vec<CardId>) -> crate::ids::GroupId {
        // The C++ container is a set: ordered, without duplicates.
        self.groups.push(crate::script::GroupData::new(cards))
    }

    /// Frees the groups Lua collected. Upstream: `Group.__gc`, which calls `duel::delete_group`; here the finalizer only
    /// queues the id, because it can run inside any allocation. A group with a strong reference belongs to the core
    /// and stays (a script can call the finalizer by hand).
    pub(crate) fn free_collected_groups(&mut self) {
        for id in self.lua_ref.take_collected_groups() {
            let id = crate::ids::GroupId(id);
            if self
                .groups
                .get(id.0 as usize)
                .is_some_and(|g| g.lua.strong == 0)
            {
                self.groups.remove(id);
            }
        }
    }

    pub(crate) fn group_cards(&self, group: crate::ids::GroupId) -> Vec<CardId> {
        self.groups
            .get(group.0 as usize)
            .map(|g| g.container.clone())
            .unwrap_or_default()
    }

    /// The cards of a group to read in place; empty when the group does not exist.
    pub(crate) fn group_slice(&self, group: crate::ids::GroupId) -> &[CardId] {
        self.groups
            .get(group.0 as usize)
            .map_or(&[], |g| &g.container[..])
    }

    pub(crate) fn group_mut(
        &mut self,
        group: crate::ids::GroupId,
    ) -> Option<&mut crate::script::GroupData> {
        self.groups.get_mut(group.0 as usize)
    }

    pub(crate) fn set_group_handle(
        &mut self,
        group: crate::ids::GroupId,
        handle: crate::script::lua::ObjHandle,
    ) {
        if let Some(g) = self.groups.get_mut(group.0 as usize) {
            g.lua = handle;
        }
    }

    pub(crate) fn new_effect(&mut self, owner: CardId) -> crate::ids::EffectId {
        // `Effect.CreateEffect` sets `effect_owner = core.reason_player` (PLAYER_NONE outside of an effect).
        let reason_player = self.core.reason_player;
        self.effects.push(crate::script::effect::EffectData::new(
            Some(owner),
            reason_player,
        ));
        crate::ids::EffectId(u32::try_from(self.effects.len() - 1).expect("effect count fits u32"))
    }

    pub(crate) fn effect_mut(
        &mut self,
        effect: crate::ids::EffectId,
    ) -> Option<&mut crate::script::effect::EffectData> {
        self.effects.get_mut(effect.0 as usize)
    }

    pub(crate) fn register_effect(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
    ) -> Result<u32, String> {
        self.card_add_effect(card, effect)
    }

    /// Upstream: `field::is_player_can_discard_deck` and `field::is_player_can_discard_deck_as_cost`; `None` only when
    /// `card::is_capable_cost_to_grave` of the top card meets an effect whose handling is not ported.
    pub(crate) fn player_can_discard_deck(
        &mut self,
        player: u8,
        count: u32,
        as_cost: bool,
    ) -> Option<bool> {
        use crate::types::constants as c;
        let p = usize::from(player);
        if self.field.players[p].main.len() < count as usize
            || !self
                .filter_player_effect(player, c::EFFECT_CANNOT_DISCARD_DECK)
                .is_empty()
        {
            return Some(false);
        }
        if !as_cost {
            return Some(true);
        }
        let Some(&top) = self.field.players[p].main.last() else {
            return Some(true);
        };
        if count == 1 && u64::from(self.cards[top.0 as usize].position) & c::POS_FACEUP != 0 {
            let re = self.core.reason_effect;
            return Some(self.card_able_to_cost(
                top,
                crate::script::lua::SendTo::Grave,
                Some(player),
                1,
                re,
            ));
        }
        let cant_remove_s = !self.player_can_action(player, c::EFFECT_CANNOT_REMOVE);
        let cant_remove_o = !self.player_can_action(1 - player, c::EFFECT_CANNOT_REMOVE);
        let reason_effect = self.core.reason_effect;
        for peff in self.filter_field_effect(c::EFFECT_TO_GRAVE_REDIRECT) {
            let redirect = self.effect_get_value(peff, None, &[]) as u32;
            let p = self.effect_handler_player(peff);
            if u64::from(redirect) & c::LOCATION_REMOVED != 0 {
                if !self.card_removeable(
                    top,
                    p,
                    c::POS_FACEUP as u32,
                    c::REASON_EFFECT as u32,
                    reason_effect,
                ) {
                    continue;
                }
                if (cant_remove_s && p == player) || (cant_remove_o && p != player) {
                    continue;
                }
            }
            let (s_range, o_range) = (
                self.effects[peff.0 as usize].s_range,
                self.effects[peff.0 as usize].o_range,
            );
            if (p == player && u64::from(s_range) & c::LOCATION_DECK != 0)
                || (p != player && u64::from(o_range) & c::LOCATION_DECK != 0)
            {
                return Some(false);
            }
        }
        Some(true)
    }

    pub(crate) fn chain_handler_codes(&mut self) -> Vec<u32> {
        let effects: Vec<_> = self
            .core
            .chains
            .current_chain
            .iter()
            .map(|c| c.triggering_effect)
            .collect();
        effects
            .into_iter()
            .map(|e| match self.effect_get_handler(e) {
                Some(h) => Duel::card_get_code(self, h),
                None => 0,
            })
            .collect()
    }

    pub(crate) fn starting_hand(&self, player: u8) -> u32 {
        self.players[usize::from(player)].starting_draw
    }

    pub(crate) fn check_summoned_count(&mut self, card: Option<CardId>) -> bool {
        let p = usize::from(self.core.reason_player);
        if let Some(c) = card {
            if self
                .card_is_affected_by_effect(
                    c,
                    crate::types::constants::EFFECT_EXTRA_SUMMON_COUNT as u32,
                )
                .is_some()
            {
                return true;
            }
        }
        if p > 1 {
            return false;
        }
        let limit = self.summon_count_limit(self.core.reason_player);
        self.core.summoning.summon_count[p] < limit
    }

    pub(crate) fn increase_summoned_count(&mut self, card: Option<CardId>) -> Result<(), String> {
        if let Some(c) = card {
            if let Some(pextra) = self.card_is_affected_by_effect(
                c,
                crate::types::constants::EFFECT_EXTRA_SUMMON_COUNT as u32,
            ) {
                self.effect_get_value(pextra, Some(c), &[]);
                return Ok(());
            }
        }
        let p = usize::from(self.core.reason_player);
        if let Some(n) = self.core.summoning.summon_count.get_mut(p) {
            *n += 1;
        }
        Ok(())
    }

    pub(crate) fn duel_win(&mut self, player: u8, reason: u32) {
        let mut playerid = player;
        let c0 = !self
            .filter_player_effect(0, crate::types::constants::EFFECT_CANNOT_LOSE_EFFECT)
            .is_empty();
        let c1 = !self
            .filter_player_effect(1, crate::types::constants::EFFECT_CANNOT_LOSE_EFFECT)
            .is_empty();
        match playerid {
            0 if c1 => return,
            1 if c0 => return,
            0 | 1 => {}
            _ => {
                if c0 && c1 {
                    return;
                } else if c0 {
                    playerid = 0;
                } else if c1 {
                    playerid = 1;
                }
            }
        }
        let core = &mut self.core;
        if core.adjust.win_player == 5 {
            core.adjust.win_player = playerid;
            core.adjust.win_reason = reason;
        } else if (core.adjust.win_player == 0 && playerid == 1)
            || (core.adjust.win_player == 1 && playerid == 0)
        {
            core.adjust.win_player = 2;
            core.adjust.win_reason = reason;
        }
    }

    /// Upstream: `field::is_player_can_action`.
    pub(crate) fn player_can_action(&mut self, player: u8, code: u64) -> bool {
        self.filter_player_effect(player, code)
            .iter()
            .all(|e| self.effects[e.0 as usize].target != 0)
    }

    /// Upstream: `field::is_player_can_summon` and, with `set`, `field::is_player_can_mset`.
    pub(crate) fn player_can_summon_card(
        &mut self,
        sumtype: u32,
        player: u8,
        card: CardId,
        toplayer: u8,
        set: bool,
    ) -> bool {
        use crate::effects::CArg;
        let sumtype = sumtype | 0x1000_0000;
        let code = if set {
            c::EFFECT_CANNOT_MSET
        } else {
            c::EFFECT_CANNOT_SUMMON
        };
        let faceup = c::POS_FACEUP as i64;
        for e in self.filter_player_effect(player, code) {
            let target = self.effects[e.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = if set {
                [
                    CArg::Effect(Some(e)),
                    CArg::Card(card),
                    CArg::Int(i64::from(player)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(i64::from(toplayer)),
                    CArg::Int(c::POS_FACEDOWN as i64),
                ]
            } else {
                [
                    CArg::Effect(Some(e)),
                    CArg::Card(card),
                    CArg::Int(i64::from(player)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(faceup),
                    CArg::Int(i64::from(toplayer)),
                ]
            };
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        if set {
            return true;
        }
        let mut sumpos = c::POS_FACEUP_ATTACK as u32;
        if self.field.is_flag(c::DUEL_NORMAL_SUMMON_FACEUP_DEF)
            || !self
                .filter_player_effect(player, c::EFFECT_NORMAL_SUMMON_FACEUP_DEFENSE)
                .is_empty()
            || !self
                .filter_player_effect(player, c::EFFECT_DEVINE_LIGHT)
                .is_empty()
        {
            sumpos = c::POS_FACEUP as u32;
        }
        for e in self.filter_player_effect(player, c::EFFECT_FORCE_NORMAL_SUMMON_POSITION) {
            let target = self.effects[e.0 as usize].target;
            if target != 0 {
                let args = [
                    CArg::Effect(Some(e)),
                    CArg::Card(card),
                    CArg::Int(i64::from(player)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(i64::from(sumpos)),
                    CArg::Int(i64::from(toplayer)),
                ];
                if !self.check_condition_args(target, &args) {
                    continue;
                }
            }
            sumpos &= self.effect_get_value(e, None, &[]) as u32;
            if sumpos == 0 {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::is_player_can_flipsummon`.
    pub(crate) fn player_can_flip_summon_card(&mut self, player: u8, card: CardId) -> bool {
        use crate::effects::CArg;
        for e in self.filter_player_effect(player, c::EFFECT_CANNOT_FLIP_SUMMON) {
            let target = self.effects[e.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [
                CArg::Effect(Some(e)),
                CArg::Card(card),
                CArg::Int(i64::from(player)),
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        true
    }

    pub(crate) fn player_can_spsummon_any(&mut self, player: u8) -> bool {
        if !self.player_can_action(player, c::EFFECT_CANNOT_SPECIAL_SUMMON) {
            return false;
        }
        self.player_can_spsummon_count(player, 1)
    }

    /// Upstream: `field::is_player_can_spsummon_count`.
    pub(crate) fn player_can_spsummon_count(&mut self, player: u8, count: u32) -> bool {
        let reason_effect = self.core.reason_effect;
        for peff in self.filter_player_effect(player, c::EFFECT_LEFT_SPSUMMON_COUNT) {
            let v = self.effect_get_value_args(
                peff,
                &[
                    crate::effects::CArg::Effect(reason_effect),
                    crate::effects::CArg::Int(i64::from(player)),
                ],
            ) as i32;
            if v < count as i32 {
                return false;
            }
        }
        self.check_spsummon_counter(player, count as u8)
    }

    pub(crate) fn player_can_spsummon_card(
        &mut self,
        player: u8,
        sumtype: u32,
        sumpos: u32,
        toplayer: u8,
        card: CardId,
    ) -> bool {
        let effect = self.core.reason_effect;
        self.is_player_can_spsummon(effect, sumtype, sumpos, player, toplayer, card)
    }

    pub(crate) fn extra_summon_available(&self, player: u8) -> bool {
        !self.core.summoning.extra_summon[usize::from(player)]
    }

    pub(crate) fn script_card_column_zone(
        &mut self,
        card: CardId,
        loc: u16,
        left: u8,
        right: u8,
    ) -> u32 {
        Duel::card_column_zone(
            self,
            card,
            u32::from(loc),
            i32::from(left),
            i32::from(right),
        )
    }

    pub(crate) fn script_card_column_cards(
        &mut self,
        card: CardId,
        left: u8,
        right: u8,
    ) -> Vec<CardId> {
        Duel::card_column_cards(self, card, i32::from(left), i32::from(right))
    }

    pub(crate) fn script_card_is_all_column(&mut self, card: CardId) -> bool {
        Duel::card_is_all_column(self, card)
    }

    pub(crate) fn script_card_linked_zone(&mut self, card: CardId, free: bool) -> u32 {
        Duel::card_linked_zone(self, card, free)
    }

    pub(crate) fn script_card_linked_cards(&mut self, card: CardId) -> Vec<CardId> {
        Duel::card_linked_cards(self, card, 0)
    }

    pub(crate) fn script_card_mutual_linked_zone(&mut self, card: CardId) -> u32 {
        Duel::card_mutual_linked_zone(self, card)
    }

    pub(crate) fn script_card_mutual_linked_cards(&mut self, card: CardId) -> Vec<CardId> {
        Duel::card_mutual_linked_cards(self, card)
    }

    pub(crate) fn script_card_is_link_state(&mut self, card: CardId) -> bool {
        Duel::card_is_link_state(self, card)
    }

    pub(crate) fn script_card_is_extra_link_state(&mut self, card: CardId) -> bool {
        Duel::card_is_extra_link_state(self, card)
    }

    pub(crate) fn field_linked_zone_lua(&mut self, player: u8, free: bool) -> u32 {
        Duel::field_linked_zone(self, usize::from(player), free, false)
    }

    pub(crate) fn field_linked_cards_lua(
        &mut self,
        player: u8,
        location1: u8,
        location2: u8,
    ) -> Vec<CardId> {
        self.field_get_linked_cards(player, location1, location2)
    }

    /// `Card:IsAbleToHandAsCost` (`kind` 0), `IsAbleToDeckAsCost` (1), `IsAbleToExtraAsCost` (2) and
    /// `IsAbleToDeckOrExtraAsCost` (3): `card::is_capable_cost_to_hand`, `_deck` or `_extra`.
    pub(crate) fn card_able_to_cost_zone(
        &mut self,
        card: CardId,
        kind: u8,
        player: Option<u8>,
        re: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::processor::restrict::Dest;
        let ed = self.field.extra_deck_types();
        let extra_monster = self.cards[card.0 as usize].is_extra_deck_monster(ed);
        let dest = match kind {
            0 => Dest::Hand,
            1 => Dest::Deck,
            2 => Dest::Extra,
            _ if extra_monster => Dest::Extra,
            _ => Dest::Deck,
        };
        let p = player.unwrap_or(self.core.reason_player);
        self.card_capable_cost_to(dest, card, p, 1, re)
    }

    pub(crate) fn reason_player_value(&self) -> u8 {
        self.core.reason_player
    }

    pub(crate) fn player_can_release_lua(
        &mut self,
        player: u8,
        card: CardId,
        reason: u32,
        effect: Option<crate::ids::EffectId>,
    ) -> bool {
        self.player_can_release(player, card, reason, effect)
    }

    pub(crate) fn player_can_send_to_lua(
        &mut self,
        kind: u8,
        player: u8,
        card: CardId,
        reason: u32,
        effect: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::processor::restrict::Dest;
        let dest = match kind {
            0 => Dest::Grave,
            1 => Dest::Hand,
            2 => Dest::Deck,
            _ => Dest::Remove,
        };
        self.player_can_send_to(dest, player, card, reason, effect)
    }

    pub(crate) fn reason_effect_value(&self) -> Option<crate::ids::EffectId> {
        self.core.reason_effect
    }

    pub(crate) fn card_releasable_lua(
        &mut self,
        card: CardId,
        player: u8,
        reason: u32,
        by_effect: Option<Option<crate::ids::EffectId>>,
    ) -> bool {
        if !self.card_is_releasable_by_nonsummon(card, player, reason) {
            return false;
        }
        match by_effect {
            Some(e) => self.card_is_releasable_by_effect(card, player, e),
            None => true,
        }
    }

    pub(crate) fn card_summon_tribute_count(&mut self, card: CardId) -> Option<(u32, u32)> {
        Some(self.tribute_count(card))
    }

    pub(crate) fn summon_release_lists_lua(
        &mut self,
        target: CardId,
        mg: Option<Vec<CardId>>,
        ex: bool,
    ) -> (Vec<CardId>, Vec<CardId>, Vec<CardId>, u32) {
        let l = self.get_summon_release_list(
            target,
            mg.as_deref(),
            ex,
            0xff_00ff,
            crate::types::constants::POS_FACEUP as u32,
        );
        (l.release, l.ex_list, l.oneof, l.rcount)
    }

    pub(crate) fn lua_readjust(&mut self) -> Result<bool, String> {
        let handler = self
            .core
            .reason_effect
            .and_then(|e| self.effect_get_handler(e))
            .ok_or("Duel.Readjust needs a reason effect with a handler")?;
        let n = self.core.adjust.readjust_map.entry(handler).or_insert(0);
        *n += 1;
        if *n > 3 {
            // upstream: `send_to(adjcard, nullptr, REASON_RULE, reason_player, PLAYER_NONE, LOCATION_GRAVE, 0, POS_FACEUP)`, then yields
            let rp = crate::types::Player::from_id(self.core.reason_player);
            self.send_to_grave_by(
                vec![handler],
                None,
                crate::types::constants::REASON_RULE as u32,
                rp,
                None,
            );
            return Ok(true);
        }
        self.core.adjust.re_adjust = true;
        Ok(false)
    }

    pub(crate) fn lua_adjust_instantly(&mut self) {
        self.adjust_instant();
    }

    /// Upstream: `card::count_turn`.
    pub(crate) fn card_set_turn_counter(&mut self, card: CardId, count: u16) {
        self.cards[card.0 as usize].turn_counter = u32::from(count);
        self.emit_card_hint(
            card,
            crate::types::constants::CHINT_TURN as u8,
            u64::from(count),
        );
    }

    pub(crate) fn script_card_get_pre_set_card(&mut self, card: CardId) -> Vec<u16> {
        Duel::card_get_pre_set_card(self, card)
    }

    pub(crate) fn script_card_get_card_effect(
        &mut self,
        card: CardId,
        code: u32,
    ) -> Vec<crate::ids::EffectId> {
        Duel::card_get_card_effect(self, card, code)
    }

    pub(crate) fn script_card_get_own_effects(&self, card: CardId) -> Vec<crate::ids::EffectId> {
        Duel::card_get_own_effects(self, card)
    }

    pub(crate) fn card_effect_count(&mut self, card: CardId, code: u32) -> usize {
        self.card_filter_effect(card, code, true).len()
    }

    pub(crate) fn card_set_status(&mut self, card: CardId, status: u32, enable: bool) {
        let k = &mut self.cards[card.0 as usize];
        if enable {
            k.status |= status;
        } else {
            k.status &= !status;
        }
    }

    pub(crate) fn card_create_relation(&mut self, card: CardId, target: CardId, reset: u32) {
        self.cards[card.0 as usize].relations.insert(target, reset);
    }

    /// Upstream: `card::release_relation` (the card-target overload).
    pub(crate) fn card_release_relation(&mut self, card: CardId, target: CardId) {
        self.cards[card.0 as usize].relations.remove(&target);
    }

    /// Upstream: `card::is_has_relation` (the card-target overload).
    pub(crate) fn card_is_related_to_card(&self, card: CardId, target: CardId) -> bool {
        self.cards[card.0 as usize].relations.contains_key(&target)
    }

    pub(crate) fn card_create_effect_relation(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
    ) {
        let chain_id = self
            .core
            .chains
            .current_chain
            .iter()
            .rev()
            .find(|ch| ch.triggering_effect == effect)
            .map_or(0, |ch| ch.chain_id);
        self.cards[card.0 as usize]
            .relate_effect
            .insert((effect, chain_id));
    }

    /// Upstream: `card::release_relation` (the chain overload).
    pub(crate) fn card_release_effect_relation(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
    ) {
        let chain_id = self
            .core
            .chains
            .current_chain
            .iter()
            .rev()
            .find(|ch| ch.triggering_effect == effect)
            .map_or(0, |ch| ch.chain_id);
        self.cards[card.0 as usize]
            .relate_effect
            .remove(&(effect, chain_id));
    }

    /// Upstream: `card::clear_relate_effect`.
    pub(crate) fn card_clear_effect_relation(&mut self, card: CardId) {
        self.cards[card.0 as usize].relate_effect.clear();
    }

    /// Upstream: `card::set_material`.
    pub(crate) fn card_set_material(&mut self, card: CardId, mut materials: Vec<CardId>) {
        materials.sort_unstable();
        materials.dedup();
        for &m in &materials {
            self.cards[m.0 as usize].reason_card = Some(card);
        }
        self.cards[card.0 as usize].material_cards = materials;
        for e in self.card_filter_effect(
            card,
            crate::types::constants::EFFECT_MATERIAL_CHECK as u32,
            true,
        ) {
            self.effect_get_value(e, Some(card), &[]);
        }
    }

    pub(crate) fn card_enable_gemini_state(&mut self, card: CardId) -> crate::ids::EffectId {
        let mut e = crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
        e.kind = u16::try_from(crate::types::constants::EFFECT_TYPE_SINGLE).expect("fits");
        e.code = u32::try_from(crate::types::constants::EFFECT_GEMINI_STATUS).expect("fits");
        e.flag[0] = 0x0000_0400 | 0x0400_0000; // CANNOT_DISABLE | CLIENT_HINT
        e.description = 64;
        e.reset_flag =
            u32::try_from(crate::types::constants::RESET_EVENT).expect("fits") + 0x1fe_0000;
        self.effects.push(e);
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(card, id)
            .expect("a gemini effect is always registrable");
        id
    }

    pub(crate) fn card_activate_effects(&self, card: CardId) -> Vec<crate::ids::EffectId> {
        self.cards[card.0 as usize]
            .effects
            .field
            .0
            .iter()
            .filter(|&&(_, e)| {
                u64::from(self.effects[e.0 as usize].kind)
                    & crate::types::constants::EFFECT_TYPE_ACTIVATE
                    != 0
            })
            .map(|&(_, e)| e)
            .collect()
    }

    pub(crate) fn card_is_gemini_state(&mut self, card: CardId) -> bool {
        self.card_is_affected_by_effect(card, crate::types::constants::EFFECT_GEMINI_STATUS as u32)
            .is_some()
    }

    pub(crate) fn script_card_is_summonable(
        &mut self,
        card: CardId,
        ignore_count: bool,
        set: bool,
        peffect: Option<crate::ids::EffectId>,
        min_tribute: u32,
        zone: u32,
    ) -> bool {
        let player = self.core.reason_player;
        let Some(p) = crate::types::Player::from_id(player) else {
            return false;
        };
        if set {
            self.card_is_setable_mzone(card, p, ignore_count, peffect, min_tribute, zone)
        } else {
            self.is_can_be_summoned_with(card, p, ignore_count, peffect, min_tribute, zone)
        }
    }

    pub(crate) fn card_is_capable_attack(&mut self, card: CardId) -> bool {
        use crate::types::constants as k;
        let affected =
            |d: &mut Self, code: u64| d.card_is_affected_by_effect(card, code as u32).is_some();
        let position = u64::from(self.cards[card.0 as usize].position);
        if position & k::POS_FACEUP_ATTACK == 0
            && !(position & k::POS_FACEUP_DEFENSE != 0 && affected(self, k::EFFECT_DEFENSE_ATTACK))
        {
            return false;
        }
        if affected(self, k::EFFECT_FORBIDDEN) {
            return false;
        }
        let unstoppable = affected(self, k::EFFECT_UNSTOPPABLE_ATTACK);
        if (affected(self, k::EFFECT_CANNOT_ATTACK) || affected(self, k::EFFECT_ATTACK_DISABLED))
            && !unstoppable
        {
            return false;
        }
        let turn_player = self.infos.turn_player.id();
        self.filter_player_effect(turn_player, k::EFFECT_SKIP_BP)
            .is_empty()
    }

    /// Upstream: `field::summon` (`Processors::SummonRule`) and, with `set`, `field::mset` (`Processors::MonsterSet`).
    pub(crate) fn queue_summon(
        &mut self,
        player: u8,
        card: CardId,
        ignore_count: bool,
        set: bool,
        peffect: Option<crate::ids::EffectId>,
        min_tribute: u32,
        zone: u32,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.summoning.summon_cancelable = false;
        let unit = if set {
            crate::processor::Unit::MonsterSet {
                player: p,
                target: card,
                zone,
                ignore_count,
                proc_effect: peffect,
                min_tribute,
                extra: None,
                max_allowed: 0,
            }
        } else {
            crate::processor::Unit::SummonRule {
                player: p,
                target: card,
                zone,
                ignore_count,
                proc_effect: peffect,
                min_tribute,
                extra: None,
                max_allowed: 0,
            }
        };
        self.proc.emplace(unit);
        if !self.core.chains.current_chain.is_empty() {
            self.core.reserved = self.proc.pop_subunit();
            self.core.summoning.summoning_card = Some(card);
        }
    }

    /// Upstream: `field::special_summon_rule`.
    pub(crate) fn queue_special_summon_rule(&mut self, player: u8, card: CardId, summon_type: u32) {
        self.core.summoning.summon_cancelable = false;
        self.proc.emplace(crate::processor::Unit::SpSummonRule {
            sumplayer: player,
            target: card,
            summon_type,
            proc_effect: None,
            is_mid_chain: false,
            group: None,
            it: 0,
        });
        if !self.core.chains.current_chain.is_empty() {
            self.core.reserved = self.proc.pop_subunit();
            self.core.summoning.summoning_card = Some(card);
        }
    }

    pub(crate) fn queue_procedure_summon(
        &mut self,
        player: u8,
        card: CardId,
        summon_type: u32,
        must: Option<Vec<CardId>>,
        only: Option<Vec<CardId>>,
        minc: u32,
        maxc: u32,
    ) {
        self.core.selection.must_use_mats = must.map(|m| self.new_event_group(m));
        self.core.selection.only_use_mats = only.map(|m| self.new_event_group(m));
        self.core.selection.forced_summon_minc = minc;
        self.core.selection.forced_summon_maxc = maxc;
        self.queue_special_summon_rule(player, card, summon_type);
    }

    pub(crate) fn card_is_procedure_summonable(
        &mut self,
        card: CardId,
        card_type: u32,
        summon_type: u32,
        must: Option<Vec<CardId>>,
        only: Option<Vec<CardId>>,
        minc: u32,
        maxc: u32,
    ) -> Option<bool> {
        if self.cards[card.0 as usize].data.card_type & card_type == 0 {
            return None;
        }
        self.core.selection.must_use_mats = must.map(|m| self.new_event_group(m));
        self.core.selection.only_use_mats = only.map(|m| self.new_event_group(m));
        self.core.selection.forced_summon_minc = minc;
        self.core.selection.forced_summon_maxc = maxc;
        let player = self.core.reason_player;
        let result = self.card_is_special_summonable(card, player, summon_type);
        self.core.selection.must_use_mats = None;
        self.core.selection.only_use_mats = None;
        self.core.selection.forced_summon_minc = 0;
        self.core.selection.forced_summon_maxc = 0;
        Some(result)
    }

    pub(crate) fn fusion_material_cards(&mut self, player: u8) -> Vec<CardId> {
        use crate::types::constants as k;
        let p = usize::from(player);
        let extra = k::EFFECT_EXTRA_FUSION_MATERIAL as u32;
        let mut out: Vec<CardId> = self.field.players[p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in self.field.players[p]
            .szone
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
        {
            if self.card_is_affected_by_effect(id, extra).is_some() {
                out.push(id);
            }
        }
        for id in self.field.players[p].hand.clone() {
            if u64::from(self.cards[id.0 as usize].data.card_type) & k::TYPE_MONSTER != 0
                || self.card_is_affected_by_effect(id, extra).is_some()
            {
                out.push(id);
            }
        }
        for id in self.field.players[p].grave.clone() {
            if self.card_is_affected_by_effect(id, extra).is_some() {
                out.push(id);
            }
        }
        out
    }

    pub(crate) fn ritual_material_cards(
        &mut self,
        player: u8,
        check_level: bool,
    ) -> Option<Vec<CardId>> {
        use crate::script::lua::SendTo;
        use crate::types::constants as k;
        let p = usize::from(player);
        let extra = k::EFFECT_EXTRA_RITUAL_MATERIAL as u32;
        let reason_effect = self.core.reason_effect;
        let mut out: Vec<CardId> = Vec::new();
        let mine: Vec<CardId> = self.field.players[p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in mine {
            if (!check_level || self.card_get_level(id) > 0)
                && self.card_is_affected_by(id, reason_effect)
                && self.card_releasable_lua(
                    id,
                    player,
                    crate::types::constants::REASON_EFFECT as u32,
                    Some(reason_effect),
                )
            {
                out.push(id);
            }
        }
        let theirs: Vec<CardId> = self.field.players[1 - p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in theirs {
            let faceup = u64::from(self.cards[id.0 as usize].position) & k::POS_FACEUP != 0;
            if faceup
                && (!check_level || self.card_get_level(id) > 0)
                && self.card_is_affected_by(id, reason_effect)
                && self.card_releasable_lua(
                    id,
                    player,
                    crate::types::constants::REASON_EFFECT as u32,
                    Some(reason_effect),
                )
                && self
                    .card_is_affected_by_effect(id, k::EFFECT_EXTRA_RELEASE as u32)
                    .is_some()
            {
                out.push(id);
            }
        }
        for id in self.field.players[p].hand.clone() {
            if u64::from(self.cards[id.0 as usize].data.card_type) & k::TYPE_MONSTER != 0
                && self.card_releasable_lua(
                    id,
                    player,
                    crate::types::constants::REASON_EFFECT as u32,
                    None,
                )
            {
                out.push(id);
            }
        }
        for id in self.field.players[p].grave.clone() {
            if u64::from(self.cards[id.0 as usize].data.card_type) & k::TYPE_MONSTER != 0
                && self.card_is_affected_by_effect(id, extra).is_some()
                && self.card_able_to(id, SendTo::Remove, Some(player), k::POS_FACEUP as u32)?
            {
                out.push(id);
            }
        }
        for list in [
            self.field.players[p].main.clone(),
            self.field.players[p].extra.clone(),
        ] {
            for id in list {
                if self.card_is_affected_by_effect(id, extra).is_some()
                    && (!check_level || self.card_get_level(id) > 0)
                {
                    out.push(id);
                }
            }
        }
        for id in self.field.players[p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
        {
            for m in self.cards[id.0 as usize].xyz_materials.clone() {
                if self.card_is_affected_by_effect(m, extra).is_some() {
                    out.push(m);
                }
            }
        }
        Some(out)
    }

    pub(crate) fn ritual_release(&mut self, cards: Vec<CardId>, release_deck: bool) {
        use crate::types::constants as k;
        let (mut rel, mut rem, mut tograve) = (Vec::new(), Vec::new(), Vec::new());
        let mut to_grave_types = k::LOCATION_OVERLAY | k::LOCATION_EXTRA;
        if !release_deck {
            to_grave_types |= k::LOCATION_DECK;
        }
        for id in cards {
            let loc = u64::from(self.cards[id.0 as usize].location);
            if loc == k::LOCATION_GRAVE {
                rem.push(id);
            } else if loc & to_grave_types != 0 {
                tograve.push(id);
            } else {
                rel.push(id);
            }
        }
        let reason = (k::REASON_RITUAL | k::REASON_EFFECT | k::REASON_MATERIAL) as u32;
        let (effect, rp) = (
            self.core.reason_effect,
            crate::types::Player::from_id(self.core.reason_player),
        );
        self.send_to_cards(
            tograve,
            effect,
            reason,
            rp,
            None,
            k::LOCATION_GRAVE as u8,
            0,
            k::POS_FACEUP as u32,
            false,
        );
        self.release(rel, effect, reason, rp);
        self.send_to_cards(
            rem,
            effect,
            reason,
            rp,
            None,
            k::LOCATION_REMOVED as u8,
            0,
            k::POS_FACEUP as u32,
            false,
        );
    }

    pub(crate) fn set_fusion_materials(&mut self, cards: Vec<CardId>) {
        self.core.selection.fusion_materials = cards;
    }

    pub(crate) fn is_player_can_procedure_summon_group(
        &mut self,
        player: u8,
        summon_type: u32,
    ) -> bool {
        !self
            .procedure_group_candidates(player, summon_type, true)
            .is_empty()
    }

    /// Upstream: `field::special_summon_rule_group`.
    pub(crate) fn queue_procedure_summon_group(&mut self, player: u8, summon_type: u32) {
        self.core.summoning.summon_cancelable = false;
        self.proc
            .emplace(crate::processor::Unit::SpSummonRuleGroup {
                sumplayer: player,
                summon_type,
            });
        if !self.core.chains.current_chain.is_empty() {
            self.core.reserved = self.proc.pop_subunit();
            self.core.summoning.summoning_proc_group_type = summon_type;
        }
    }

    pub(crate) fn card_is_special_summonable_by_rule(
        &mut self,
        card: CardId,
        summon_type: u32,
    ) -> bool {
        let player = self.core.reason_player;
        self.card_is_special_summonable(card, player, summon_type)
    }

    pub(crate) fn in_effect_damage_step(&self) -> bool {
        self.core.battle.effect_damage_step != 0
    }

    pub(crate) fn calculate_damage(
        &mut self,
        attacker: CardId,
        target: Option<CardId>,
        new_attack: bool,
    ) {
        self.proc.emplace(crate::processor::Unit::DamageStep {
            attacker: Some(attacker),
            attack_target: target,
            new_attack,
            backup_phase: 0,
        });
    }

    pub(crate) fn draw_count(&mut self, player: u8) -> i32 {
        self.get_draw_count(player)
    }

    pub(crate) fn summon_cancelable(&self) -> bool {
        self.core.summoning.summon_cancelable
    }

    pub(crate) fn field_counter(&self, player: u8, own: bool, opponent: bool, kind: u16) -> u32 {
        let mut total = 0;
        for (i, wanted) in [
            (usize::from(player), own),
            (1 - usize::from(player), opponent),
        ] {
            if !wanted {
                continue;
            }
            let pf = &self.field.players[i];
            for id in pf.mzone.iter().chain(pf.szone.iter()).flatten() {
                total += self.card_counter(*id, kind);
            }
        }
        total
    }

    pub(crate) fn card_by_card_id(&self, id: u32) -> Option<CardId> {
        let idx = id.checked_sub(2)? as usize;
        (idx < self.cards.len() && self.core.adjust.temp_card != Some(CardId(idx as u32)))
            .then_some(CardId(idx as u32))
    }

    pub(crate) fn player_can_place_counter(
        &mut self,
        player: u8,
        kind: u16,
        count: u16,
        card: CardId,
    ) -> Option<bool> {
        Some(self.player_can_place_counter_on(player, card, kind, count))
    }

    pub(crate) fn player_can_remove_counter(
        &mut self,
        player: u8,
        own: bool,
        opponent: bool,
        kind: u16,
        count: u16,
        reason: u32,
    ) -> bool {
        // upstream: `field::is_player_can_remove_counter` (the plain count, then any activateable `EFFECT_RCOUNTER_REPLACE` effect)
        if self.field_counter_total(player, own, opponent, kind) >= u32::from(count) {
            return true;
        }
        self.rcounter_replace_check(player, kind, count, reason)
    }

    /// Upstream: `field::remove_counter` without a card (`Duel.RemoveCounter`).
    pub(crate) fn start_remove_field_counter(
        &mut self,
        player: u8,
        own: bool,
        opponent: bool,
        kind: u16,
        count: u16,
        reason: u32,
    ) {
        self.proc.emplace(crate::processor::Unit::RemoveCounter {
            card: None,
            rplayer: player,
            own,
            opponent,
            countertype: kind,
            count,
            reason,
        });
    }

    pub(crate) fn start_select_disable_field(
        &mut self,
        player: u8,
        count: u8,
        location1: u16,
        location2: u16,
        filter: Option<u32>,
        all_field: bool,
    ) -> bool {
        use crate::types::constants as k;
        let pzone_flags = self.field.get_pzone_zones_flag();
        let emz = self.field.is_flag(k::DUEL_EMZONE);
        let mut base: u32 = 0xe0e0_e0e0;
        if all_field {
            base = if emz { 0x0080_0080 } else { 0x00E0_00E0 };
            base |= pzone_flags;
        }
        let filter = base | filter.unwrap_or(base);
        let (mzone, szone) = (k::LOCATION_MZONE as u8, k::LOCATION_SZONE as u8);
        let mut flag: u32 = 0xffff_ffff;
        let mut total = 0i32;
        for (round, who) in [(0usize, usize::from(player)), (1, 1 - usize::from(player))] {
            let loc = if round == 0 { location1 } else { location2 };
            let shift = if round == 0 { 0 } else { 16 };
            let pl = crate::types::Player::from_id(who as u8).expect("player id");
            if u64::from(loc) & k::LOCATION_MZONE != 0 {
                let (ct, mut plist) = self.useable_count_other(None, who as u8, mzone, 2, 0, 0xff);
                let mut ct = ct;
                if all_field {
                    plist &= !0x60;
                    for seq in [5u32, 6] {
                        if self.field.is_location_useable(pl, mzone, seq) {
                            ct += 1
                        } else {
                            plist |= 1 << seq
                        }
                    }
                }
                total += ct;
                flag = (flag & !(0xff << shift)) | (plist << shift);
            }
            if u64::from(loc) & k::LOCATION_SZONE != 0 {
                let (ct, mut plist) = self.useable_count_other(None, who as u8, szone, 2, 0, 0xff);
                let mut ct = ct;
                if all_field {
                    plist &= !0xe0;
                    for seq in [5u32, 6, 7] {
                        if self.field.is_location_useable(pl, szone, seq) {
                            ct += 1
                        } else {
                            plist |= 1 << seq
                        }
                    }
                }
                total += ct;
                flag = (flag & !(0xff << (8 + shift))) | (plist << (8 + shift));
            }
        }
        flag |= filter | if all_field { 0x0080_0080 } else { 0xe0e0_e0e0 };
        let count = i32::from(count).min(total);
        if count <= 0 {
            return false;
        }
        let Some(p) = crate::types::Player::from_id(player) else {
            return false;
        };
        self.proc.emplace(crate::processor::Unit::SelectPlace {
            player: p,
            flag,
            count: count as u8,
            disable_field: true,
        });
        true
    }

    pub(crate) fn start_select_field_zone(
        &mut self,
        player: u8,
        count: u8,
        location1: u16,
        location2: u16,
        filter: Option<u32>,
    ) -> bool {
        use crate::types::constants as k;
        let mut filter = filter.unwrap_or(0xe0e0_e0e0);
        filter |= if self.field.is_flag(k::DUEL_EMZONE) {
            0x0080_0080
        } else {
            0x00E0_00E0
        };
        filter |= self.field.get_pzone_zones_flag();
        let mut flag: u32 = 0xffff_ffff;
        if u64::from(location1) & k::LOCATION_MZONE != 0 {
            flag &= 0xffff_ff00;
        }
        if u64::from(location1) & k::LOCATION_SZONE != 0 {
            flag &= 0xffff_00ff;
        }
        if u64::from(location2) & k::LOCATION_MZONE != 0 {
            flag &= 0xff00_ffff;
        }
        if u64::from(location2) & k::LOCATION_SZONE != 0 {
            flag &= 0x00ff_ffff;
        }
        flag |= filter;
        if flag == 0xffff_ffff {
            return false;
        }
        let Some(p) = crate::types::Player::from_id(player) else {
            return false;
        };
        self.proc.emplace(crate::processor::Unit::SelectPlace {
            player: p,
            flag,
            count,
            disable_field: true,
        });
        true
    }

    pub(crate) fn place_selection_mask(&self, player: u8, count: u8) -> u32 {
        let mut mask = 0u32;
        let mut at = 0usize;
        for _ in 0..count {
            let byte = |i: usize| i32::from(self.returns.get(i).copied().unwrap_or(0) as i8);
            let (p, l, s) = (byte(at), byte(at + 1), byte(at + 2));
            let shift = s
                + if p == i32::from(player) { 0 } else { 16 }
                + if l == crate::types::constants::LOCATION_MZONE as i32 {
                    0
                } else {
                    8
                };
            mask |= 1u32.wrapping_shl(shift as u32);
            at += 3;
        }
        mask
    }

    pub(crate) fn script_card_synchro_level(&mut self, card: CardId, scard: Option<CardId>) -> u32 {
        Duel::card_synchro_level(self, card, scard)
    }

    pub(crate) fn script_card_ritual_level(&mut self, card: CardId, scard: Option<CardId>) -> u32 {
        Duel::card_ritual_level(self, card, scard)
    }

    pub(crate) fn script_card_check_xyz_level(
        &mut self,
        card: CardId,
        xyz: Option<CardId>,
        lv: u32,
    ) -> bool {
        Duel::card_check_xyz_level(self, card, xyz, lv)
    }

    /// Upstream: `card::is_not_tuner(scard, playerid)`.
    pub(crate) fn card_is_not_tuner(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        player: u8,
    ) -> bool {
        use crate::types::constants as c;
        let ctx = crate::card_props::SummonCtx {
            scard,
            sumtype: 0x4600_0000,
            player,
        };
        if u64::from(self.card_get_type_ctx(card, ctx)) & c::TYPE_TUNER == 0 {
            return true;
        }
        for e in self.card_filter_effect(card, c::EFFECT_NONTUNER as u32, false) {
            if self.effects[e.0 as usize].value == 0 || self.effect_get_value(e, scard, &[]) != 0 {
                return true;
            }
        }
        false
    }

    /// `(code, alias_or_0)` of the original code rule; `None` while `EFFECT_ADD_CODE` effects exist.
    /// `Card.GetOriginalCodeRule` / `IsOriginalCodeRule`: the code (alias when there is no `EFFECT_ADD_CODE` effect) and, when
    /// an `EFFECT_ADD_CODE` effect applies, the value of the last one (in effect order).
    pub(crate) fn card_original_code_rule(&mut self, card: CardId) -> (u32, Option<u32>) {
        use crate::types::constants as c;
        let eset = self.card_filter_effect(card, c::EFFECT_ADD_CODE as u32, true);
        let d = &self.cards[card.0 as usize].data;
        let (alias, code) = (d.alias, d.code);
        if alias != 0 && eset.is_empty() {
            return (alias, None);
        }
        let other = eset.last().map(|&e| {
            u32::try_from(self.effect_get_value(e, Some(card), &[]) & 0xffff_ffff).unwrap_or(0)
        });
        (code, other)
    }

    pub(crate) fn effect_activatable_lua(
        &mut self,
        effect: crate::ids::EffectId,
        player: u8,
        neglect_loc: bool,
        neglect_target: bool,
    ) -> bool {
        let evt = self.core.triggers.nil_event.clone();
        self.effect_is_activateable(
            effect,
            player,
            &evt,
            [false, false, neglect_target, neglect_loc, false],
        )
    }

    pub(crate) fn lua_change_target_cards(&mut self, chaincount: u8, targets: Vec<CardId>) {
        self.change_target_cards(chaincount, targets);
    }

    pub(crate) fn lua_change_target_player(&mut self, chaincount: u8, player: u8) {
        self.change_target_player(chaincount, player);
    }

    pub(crate) fn lua_change_target_param(&mut self, chaincount: u8, param: i32) {
        self.change_target_param(chaincount, param);
    }

    pub(crate) fn lua_check_chain_target(&mut self, chaincount: u8, card: CardId) -> bool {
        self.check_chain_target(chaincount, card)
    }

    pub(crate) fn chain_event(&self, chain_count: u32) -> Option<crate::chain::TEvent> {
        self.chain_index(chain_count)
            .map(|i| self.chain_at(i).evt.clone())
    }

    pub(crate) fn chain_operation_count(&self, chain_count: u32) -> Option<usize> {
        self.chain_index(chain_count)
            .map(|i| self.chain_at(i).opinfos.len())
    }

    pub(crate) fn clear_chain_target_cards(&mut self) {
        if let Some(i) = self.chain_index(0) {
            if let Some(g) = self.chain_at(i).target_cards {
                self.groups[g.0 as usize].container.clear();
            }
        }
    }

    pub(crate) fn start_announce_mask(
        &mut self,
        player: u8,
        count: u8,
        available: u64,
        attribute: bool,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.proc.emplace(crate::processor::Unit::AnnounceMask {
            player: p,
            count,
            available,
            attribute,
        });
    }

    pub(crate) fn start_select_card_codes(
        &mut self,
        player: u8,
        min: u16,
        max: u16,
        cancelable: bool,
        codes: Vec<u32>,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_cards_codes = codes
            .iter()
            .enumerate()
            .map(|(i, &c)| (c, i as u32 + 1))
            .collect();
        self.proc.emplace(crate::processor::Unit::SelectCardCodes {
            player: p,
            cancelable,
            min,
            max,
        });
    }

    pub(crate) fn return_card_codes(&self) -> (bool, Vec<(u32, u32)>) {
        self.core.selection.return_card_codes.clone()
    }

    pub(crate) fn release_candidates(
        &mut self,
        player: u8,
        use_hand: bool,
        use_oppo: bool,
        filtered: bool,
        exclude: &[CardId],
        reason: u32,
    ) -> Vec<(CardId, bool)> {
        use crate::types::constants as c;
        let p = usize::from(player);
        let mut mine: Vec<CardId> = self.field.players[p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        if use_hand {
            mine.extend(self.field.players[p].hand.iter().copied());
        }
        let mut out = Vec::new();
        for id in mine {
            if !exclude.contains(&id) && self.card_releasable_lua(id, player, reason, None) {
                out.push((id, false));
            }
        }
        let theirs: Vec<CardId> = self.field.players[1 - p]
            .mzone
            .iter()
            .flatten()
            .copied()
            .collect();
        for id in theirs {
            if exclude.contains(&id)
                || (self.cards[id.0 as usize].position as u64 & c::POS_FACEUP == 0 && filtered)
            {
                continue;
            }
            if self.card_releasable_lua(id, player, reason, None) {
                out.push((id, !use_oppo));
            }
        }
        out
    }

    pub(crate) fn release_lists_from(
        &mut self,
        cands: &[(CardId, bool)],
        reason: u32,
    ) -> crate::processor::SummonReleaseList {
        use crate::types::constants as c;
        let mut l = crate::processor::SummonReleaseList::default();
        let mut oneof_max = 0;
        for &(id, extra) in cands {
            self.cards[id.0 as usize].release_param = 1;
            if !extra {
                l.release.push(id);
                l.rcount += 1;
            } else if self
                .card_is_affected_by_effect(id, c::EFFECT_EXTRA_RELEASE as u32)
                .is_some()
            {
                l.ex_list.push(id);
                l.rcount += 1;
            } else {
                let Some(pe) =
                    self.card_is_affected_by_effect(id, c::EFFECT_EXTRA_RELEASE_NONSUM as u32)
                else {
                    continue;
                };
                let d = &self.effects[pe.0 as usize];
                if d.flag[0] & crate::chain::eflag::COUNT_LIMIT != 0 && d.count_limit == 0 {
                    continue;
                }
                let args = [
                    crate::effects::CArg::Effect(self.core.reason_effect),
                    crate::effects::CArg::Int(i64::from(reason)),
                    crate::effects::CArg::Int(i64::from(self.core.reason_player)),
                ];
                if !self.effect_check_value_condition(pe, &args) {
                    continue;
                }
                l.oneof.push(id);
                oneof_max = 1;
            }
        }
        l.rcount += oneof_max;
        for v in [&mut l.release, &mut l.ex_list, &mut l.oneof] {
            v.sort_unstable();
            v.dedup();
        }
        l
    }

    pub(crate) fn check_release_list_lua(
        &mut self,
        player: u8,
        min: u16,
        lists: crate::processor::SummonReleaseList,
        check_field: bool,
        to_check: Option<CardId>,
        toplayer: u8,
        zone: u32,
    ) -> bool {
        use crate::types::constants as c;
        let mut relcard = lists.release;
        relcard.extend(lists.ex_list);
        relcard.sort_unstable();
        relcard.dedup();
        let oneof = lists.oneof;
        let mut has_to_choose_one = false;
        let mut must_choose_one = Vec::new();
        if check_field {
            let reason = crate::zones::LOCATION_REASON_TOFIELD;
            let zone = zone
                & 0x1f
                & self.forced_zones(to_check, player, c::LOCATION_MZONE as u8, toplayer, reason);
            let ct = self.release_useable_count(to_check, player, toplayer, zone);
            if ct < i32::from(min) {
                has_to_choose_one = true;
                for &id in &relcard {
                    let k = &self.cards[id.0 as usize];
                    if u64::from(k.location) == c::LOCATION_MZONE
                        && k.controller.is_some_and(|q| q.id() == player)
                        && (zone >> k.sequence) & 1 != 0
                    {
                        must_choose_one.push(id);
                    }
                }
            }
        }
        if has_to_choose_one && must_choose_one.is_empty() {
            return false;
        }
        let mut has_oneof = false;
        for id in self.core.selection.must_select_cards.clone() {
            if let Some(at) = relcard.iter().position(|&x| x == id) {
                relcard.remove(at);
            } else if !has_oneof && oneof.contains(&id) {
                has_oneof = true;
            } else {
                return false;
            }
        }
        let mut rcount = relcard.len();
        if !has_oneof && !oneof.is_empty() {
            rcount += 1;
        }
        rcount >= usize::from(min)
    }

    pub(crate) fn start_select_release(
        &mut self,
        player: u8,
        cancelable: bool,
        min: u16,
        max: u16,
        lists: crate::processor::SummonReleaseList,
        check_field: bool,
        to_check: Option<CardId>,
        toplayer: u8,
        zone: u32,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.release_cards = lists.release;
        self.core.selection.release_cards_ex = lists.ex_list;
        self.core.selection.release_cards_ex_oneof = lists.oneof;
        self.proc.emplace(crate::processor::Unit::SelectRelease {
            player: p,
            cancelable,
            min,
            max,
            check_field,
            to_check,
            toplayer,
            zone,
            must: None,
            extra_release_nonsum_effect: None,
        });
    }

    pub(crate) fn check_tribute_lua(
        &mut self,
        target: CardId,
        min: u16,
        max: u16,
        mg: Option<Vec<CardId>>,
        toplayer: u8,
        zone: u32,
    ) -> bool {
        self.check_tribute_full(
            target,
            i32::from(min),
            i32::from(max),
            mg.as_deref(),
            toplayer,
            zone,
            0xff_00ff,
            crate::types::constants::POS_FACEUP as u32,
        )
    }

    /// Upstream: `field::select_tribute_cards`.
    pub(crate) fn start_select_tribute(
        &mut self,
        player: u8,
        cancelable: bool,
        min: u16,
        max: u16,
        toplayer: u8,
        zone: u32,
        target: CardId,
        lists: crate::processor::SummonReleaseList,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.release_cards = lists.release;
        self.core.selection.release_cards_ex = lists.ex_list;
        self.core.selection.release_cards_ex_oneof = lists.oneof;
        self.proc.emplace(crate::processor::Unit::SelectTribute {
            player: p,
            cancelable,
            min: min as u8,
            max: max as u8,
            zone,
            target: Some(target),
            toplayer,
            must: Vec::new(),
            extra_release_effect: None,
        });
    }

    pub(crate) fn start_select_unselect(
        &mut self,
        player: u8,
        cancelable: bool,
        min: u16,
        max: u16,
        finishable: bool,
        select: Vec<CardId>,
        unselect: Vec<CardId>,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_cards = select;
        self.core.selection.unselect_cards = unselect;
        self.proc
            .emplace(crate::processor::Unit::SelectUnselectCard {
                player: p,
                cancelable,
                min,
                max,
                finishable,
            });
    }

    /// Upstream: `field::xyz_overlay`.
    pub(crate) fn start_overlay(
        &mut self,
        target: CardId,
        materials: Vec<CardId>,
        send_materials_to_grave: bool,
    ) {
        self.proc.emplace(crate::processor::Unit::XyzOverlay {
            target,
            materials,
            send_materials_to_grave,
        });
    }

    pub(crate) fn card_attack_info(&self, card: CardId) -> crate::script::lua::AttackInfo {
        let k = &self.cards[card.0 as usize];
        crate::script::lua::AttackInfo {
            announce: k.attack_announce_count,
            attacked_count: k.attacked_count,
            attacked: k.attacked_cards.cards(),
            attacked_len: k.attacked_cards.len(),
            battled: k.battled_cards.cards(),
            battled_len: k.battled_cards.len(),
            direct: k.attacked_cards.has_direct(),
        }
    }

    pub(crate) fn battled_count(&self, player: u8) -> u32 {
        self.core.battle.battled_count[usize::from(player)]
    }

    pub(crate) fn card_overlay_cards(&self, card: CardId) -> Vec<CardId> {
        let mut v = self.cards[card.0 as usize].xyz_materials.clone();
        v.sort_unstable();
        v
    }

    pub(crate) fn card_overlay_target(&self, card: CardId) -> Option<CardId> {
        self.cards[card.0 as usize].overlay_target
    }

    pub(crate) fn overlay_cards(
        &self,
        player: u8,
        own: bool,
        oppo: bool,
        group: Option<Vec<CardId>>,
    ) -> Vec<CardId> {
        self.overlay_cards_of(player, own, oppo, group)
    }

    pub(crate) fn get_overlay_count(
        &self,
        player: u8,
        own: bool,
        oppo: bool,
        group: Option<Vec<CardId>>,
    ) -> usize {
        self.overlay_count(player, own, oppo, group)
    }

    pub(crate) fn remove_overlay_replace_available(
        &mut self,
        player: u8,
        min: u16,
        reason: u32,
    ) -> bool {
        // upstream: `field::is_player_can_remove_overlay_card`, after the plain count check
        let evt = crate::chain::TEvent {
            event_cards: None,
            event_player: player,
            event_value: u32::from(min),
            reason,
            reason_effect: self.core.reason_effect,
            reason_player: player,
            ..Default::default()
        };
        self.effect_replace_check(
            crate::types::constants::EFFECT_OVERLAY_REMOVE_REPLACE as u32,
            &evt,
        )
    }

    /// Upstream: `field::remove_overlay_card`.
    pub(crate) fn start_remove_overlay(
        &mut self,
        reason: u32,
        group: Option<Vec<CardId>>,
        rplayer: u8,
        own: bool,
        oppo: bool,
        min: u16,
        max: u16,
    ) {
        self.proc.emplace(crate::processor::Unit::RemoveOverlay {
            reason,
            group,
            rplayer,
            own,
            oppo,
            min,
            max,
            used_replace: false,
            replaced: 0,
        });
    }

    pub(crate) fn card_set_card_target(&mut self, card: CardId, target: CardId) {
        self.card_add_card_target(card, target);
    }

    pub(crate) fn card_cancel_target(&mut self, card: CardId, target: CardId) {
        self.card_cancel_card_target(card, target);
    }

    pub(crate) fn card_target_cards(&self, card: CardId) -> Vec<CardId> {
        self.cards[card.0 as usize].target_cards.clone()
    }

    pub(crate) fn card_target_owners(&self, card: CardId) -> Vec<CardId> {
        self.cards[card.0 as usize].target_owner.clone()
    }

    pub(crate) fn start_announce_card(&mut self, player: u8, options: Vec<u64>) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_options = options;
        self.proc
            .emplace(crate::processor::Unit::AnnounceCard { player: p });
    }

    pub(crate) fn start_rock_paper_scissors(&mut self, repeat: bool) {
        self.proc
            .emplace(crate::processor::Unit::RockPaperScissors {
                repeat,
                hand0: 0,
                asking: Player::One,
            });
    }

    pub(crate) fn start_announce_number(&mut self, player: u8, options: Vec<u64>) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_options = options;
        self.proc
            .emplace(crate::processor::Unit::AnnounceNumber { player: p });
    }

    pub(crate) fn last_return_u64(&self) -> u64 {
        let mut raw = [0u8; 8];
        for (i, b) in raw.iter_mut().enumerate() {
            *b = self.returns.get(i).copied().unwrap_or(0);
        }
        u64::from_le_bytes(raw)
    }

    pub(crate) fn start_select_position(&mut self, player: u8, code: u32, positions: u8) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.proc.emplace(crate::processor::Unit::SelectPosition {
            player: p,
            code,
            positions: u32::from(positions),
        });
    }

    pub(crate) fn hint_timing_hit(&self, mask: u32) -> bool {
        self.core.hint_timing.iter().any(|t| t & mask != 0)
    }

    pub(crate) fn environment(&mut self) -> Option<(u32, u8)> {
        use crate::types::constants as c;
        for p in 0..2usize {
            if let Some(id) = self.field.players[p].szone[5] {
                let k = &self.cards[id.0 as usize];
                if u64::from(k.position) & c::POS_FACEUP != 0
                    && k.status & c::STATUS_EFFECT_ENABLED as u32 != 0
                {
                    let ctl = k.controller.map_or(2, |q| q.id());
                    return Some((self.card_get_code(id), ctl));
                }
            }
        }
        // upstream: the last available `EFFECT_CHANGE_ENVIRONMENT` effect (sorted by effect id) names the environment
        if let Some(&e) = self
            .filter_field_effect(c::EFFECT_CHANGE_ENVIRONMENT)
            .last()
        {
            let code = self.effect_get_value(e, None, &[]) as u32;
            return Some((code, self.effect_handler_player(e)));
        }
        Some((0, 2))
    }

    pub(crate) fn player_can_do(
        &mut self,
        player: u8,
        code: u64,
        card: Option<CardId>,
    ) -> Option<bool> {
        use crate::types::constants as c;
        let effs = self.filter_player_effect(player, code);
        for e in &effs {
            if self.effects[e.0 as usize].target == 0 {
                return Some(false);
            }
        }
        if card.is_none() {
            // the player-only form is `field::is_player_can_action`: only the missing targets count
            return Some(true);
        }
        if !effs.is_empty() {
            // `check_condition(peff->target, ...)` runs a Lua function; not ported here
            return None;
        }
        if let Some(card) = card {
            if code == c::EFFECT_CANNOT_TO_HAND {
                let ed = self.field.extra_deck_types();
                if self.cards[card.0 as usize].is_extra_deck_monster(ed) {
                    return self.player_can_do(player, c::EFFECT_CANNOT_TO_DECK, Some(card));
                }
            }
        }
        Some(true)
    }

    /// Upstream: `field::is_player_can_draw`, plus the deck size check of `Duel.IsPlayerCanDraw`.
    pub(crate) fn player_can_draw(&mut self, player: u8, count: u32) -> bool {
        let affected = self
            .is_player_affected_by_effect(player, crate::types::constants::EFFECT_CANNOT_DRAW)
            .is_some();
        !affected && self.field.players[usize::from(player)].main.len() >= count as usize
    }

    pub(crate) fn register_global_effect(
        &mut self,
        effect: crate::ids::EffectId,
        player: u8,
    ) -> Result<(), String> {
        self.field_add_effect_for(effect, player)
    }

    pub(crate) fn player_effects_with_code(
        &mut self,
        player: u8,
        code: u32,
    ) -> Vec<crate::ids::EffectId> {
        self.filter_player_effect(player, u64::from(code))
    }

    pub(crate) fn player_affected_by_effect(
        &mut self,
        player: u8,
        code: u32,
    ) -> Option<crate::ids::EffectId> {
        self.is_player_affected_by_effect(player, u64::from(code))
    }

    pub(crate) fn player_effects_any_code(
        &mut self,
        player: u8,
        code: u32,
    ) -> Vec<crate::ids::EffectId> {
        let all: Vec<(u32, crate::ids::EffectId)> = self.field.effects.aura.0.clone();
        all.into_iter()
            .filter(|&(k, e)| {
                (code == 0 || k == code)
                    && self.effect_is_target_player(e, player)
                    && self.effect_is_available(e)
            })
            .map(|(_, e)| e)
            .collect()
    }

    pub(crate) fn remove_global_effect(&mut self, effect: crate::ids::EffectId) {
        self.field_remove_global_effect(effect);
    }

    pub(crate) fn activity_count(&self, player: u8, activity: u8) -> Option<u32> {
        let idx = match activity {
            1 => crate::processor::ACT_SUMMON,
            2 => crate::processor::ACT_NORMALSUMMON,
            3 => crate::processor::ACT_SPSUMMON,
            4 => crate::processor::ACT_FLIPSUMMON,
            5 => crate::processor::ACT_ATTACK,
            6 => crate::processor::ACT_BATTLE_PHASE,
            _ => return None,
        };
        Some(self.core.counts.activity[usize::from(player)][idx])
    }

    /// Upstream: `field::is_able_to_enter_bp`.
    pub(crate) fn is_able_to_enter_bp(&mut self) -> bool {
        use crate::types::constants as c;
        let tp = self.infos.turn_player.id();
        (self.field.is_flag(c::DUEL_ATTACK_FIRST_TURN)
            || self.infos.turn_id != 1
            || !self
                .filter_player_effect(tp, c::EFFECT_BP_FIRST_TURN)
                .is_empty())
            && self.infos.phase < c::PHASE_BATTLE_START as u32
            && self
                .filter_player_effect(tp, c::EFFECT_CANNOT_BP)
                .is_empty()
    }

    pub(crate) fn script_special_summon(
        &mut self,
        cards: Vec<CardId>,
        sumtype: u32,
        sumplayer: u8,
        playerid: u8,
        nocheck: bool,
        nolimit: bool,
        positions: u32,
        zone: u32,
    ) {
        Duel::special_summon(
            self, cards, sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone,
        );
    }

    pub(crate) fn script_special_summon_step(
        &mut self,
        card: CardId,
        sumtype: u32,
        sumplayer: u8,
        playerid: u8,
        nocheck: bool,
        nolimit: bool,
        positions: u32,
        zone: u32,
    ) {
        Duel::special_summon_step(
            self, card, sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone,
        );
    }

    pub(crate) fn script_special_summon_complete(&mut self) -> bool {
        if self.core.summoning.special_summoning.is_empty()
            && self.core.summoning.ss_tograve_set.is_empty()
        {
            self.core.selection.operated_set.clear();
            return false;
        }
        Duel::special_summon_complete(self);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn script_card_can_be_special_summoned(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
        sumtype: u32,
        sumpos: u32,
        sumplayer: u8,
        toplayer: u8,
        nocheck: bool,
        nolimit: bool,
        zone: u32,
    ) -> bool {
        Duel::card_can_be_special_summoned(
            self, card, effect, sumtype, sumpos, sumplayer, toplayer, nocheck, nolimit, zone,
        )
    }

    pub(crate) fn card_summon_info(&self, card: CardId) -> (u32, u8, u8) {
        let k = &self.cards[card.0 as usize];
        (
            k.summon_type & 0xff00_ffff,
            k.summon_location,
            k.summon_player.map_or(0, |p| p.id()),
        )
    }

    pub(crate) fn operated_cards(&self) -> Vec<CardId> {
        self.core.selection.operated_set.clone()
    }

    pub(crate) fn effect_check_count(&mut self, effect: crate::ids::EffectId, player: u8) -> bool {
        self.effect_check_count_limit(effect, player)
    }

    pub(crate) fn effect_use_count(
        &mut self,
        effect: crate::ids::EffectId,
        player: u8,
        count: u32,
        oath_only: bool,
        restore: bool,
    ) {
        let oath = u64::from(self.effects[effect.0 as usize].count_flag)
            & crate::types::constants::EFFECT_COUNT_CODE_OATH
            != 0;
        if oath_only && !oath {
            return;
        }
        for _ in 0..count {
            if restore {
                self.effect_inc_count(effect, player);
            } else {
                self.effect_dec_count(effect, player);
            }
        }
    }

    pub(crate) fn reset_effect_object(&mut self, effect: crate::ids::EffectId) {
        self.effect_object_reset(effect);
    }

    pub(crate) fn reason_effect(&self) -> Option<crate::ids::EffectId> {
        self.core.reason_effect
    }

    pub(crate) fn reset_card(&mut self, card: CardId, id: u32, reset_type: u32) {
        self.card_reset(card, id, reset_type);
    }

    pub(crate) fn single_effects_with_code(
        &self,
        card: CardId,
        code: u32,
    ) -> Vec<crate::ids::EffectId> {
        self.cards[card.0 as usize]
            .effects
            .single
            .0
            .iter()
            .filter(|&&(k, _)| k == code)
            .map(|&(_, e)| e)
            .collect()
    }

    pub(crate) fn filter_effect(&mut self, card: CardId, code: u32) -> Vec<crate::ids::EffectId> {
        self.card_filter_effect(card, code, true)
    }

    pub(crate) fn effect_handle(
        &self,
        effect: crate::ids::EffectId,
    ) -> crate::script::lua::ObjHandle {
        self.effects
            .get(effect.0 as usize)
            .map(|e| e.lua.clone())
            .unwrap_or_default()
    }

    pub(crate) fn effect_handler_card(&self, effect: crate::ids::EffectId) -> Option<CardId> {
        self.effect_get_handler(effect)
    }

    pub(crate) fn effect_owner_card(&self, effect: crate::ids::EffectId) -> Option<CardId> {
        self.effect_get_owner(effect)
    }

    pub(crate) fn script_effect_handler_player(&self, effect: crate::ids::EffectId) -> u8 {
        Duel::effect_handler_player(self, effect)
    }

    pub(crate) fn script_card_get_code(&mut self, card: CardId) -> u32 {
        Duel::card_get_code(self, card)
    }

    pub(crate) fn script_card_get_level(&mut self, card: CardId) -> u32 {
        Duel::card_get_level(self, card)
    }

    pub(crate) fn script_card_get_rank(&mut self, card: CardId) -> u32 {
        Duel::card_get_rank(self, card)
    }

    pub(crate) fn script_card_get_link(&mut self, card: CardId) -> u32 {
        Duel::card_get_link(self, card)
    }

    pub(crate) fn script_card_get_link_marker(&mut self, card: CardId) -> u32 {
        Duel::card_get_link_marker(self, card)
    }

    pub(crate) fn card_get_stat(&mut self, card: CardId, stat: crate::script::lua::Stat) -> i32 {
        use crate::script::lua::Stat;
        match stat {
            Stat::Attack => Duel::card_get_attack(self, card),
            Stat::Defense => Duel::card_get_defense(self, card),
            Stat::BaseAttack => Duel::card_get_base_attack(self, card),
            Stat::BaseDefense => Duel::card_get_base_defense(self, card),
        }
    }

    pub(crate) fn script_card_get_set_card(&mut self, card: CardId) -> Vec<u16> {
        Duel::card_get_set_card(self, card)
    }

    pub(crate) fn script_card_get_another_code(&mut self, card: CardId) -> u32 {
        Duel::card_get_another_code(self, card)
    }

    pub(crate) fn script_card_get_type(&mut self, card: CardId) -> u32 {
        Duel::card_get_type(self, card)
    }

    pub(crate) fn script_card_get_type_ctx(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> u32 {
        Duel::card_get_type_ctx(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
    }

    pub(crate) fn script_card_get_race_ctx(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> u64 {
        Duel::card_get_race_ctx(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
    }

    pub(crate) fn script_card_get_attribute_ctx(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> u32 {
        Duel::card_get_attribute_ctx(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
    }

    pub(crate) fn script_card_get_summon_set_card(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> Vec<u16> {
        Duel::card_get_summon_set_card(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
    }

    pub(crate) fn script_card_get_summon_codes(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> Vec<u32> {
        Duel::card_get_summon_codes(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
    }

    pub(crate) fn script_matching_candidates(
        &self,
        player: u8,
        location1: u16,
        location2: u16,
    ) -> Vec<CardId> {
        Duel::matching_candidates(self, player, location1, location2)
    }

    /// Fork extension (md, `MSG_NO_CANDIDATE`): a matching query over `player`'s hand alone
    /// found `found` of the `wanted` cards, its filter being given `args`. A Special Summon
    /// search passes the summoning effect to its filter (`IsCanBeSpecialSummoned(e, ..)`); a
    /// cost, Set or Normal Summon search does not. Reports the resolving link once, when that
    /// search came up short and `player` could otherwise have Special Summoned.
    pub(crate) fn script_note_hand_search(
        &mut self,
        player: u8,
        location1: u16,
        location2: u16,
        found: usize,
        wanted: usize,
        args: &[crate::ids::EffectId],
    ) {
        use crate::types::constants as c;
        if found >= wanted
            || u64::from(location1) != c::LOCATION_HAND
            || location2 != 0
            || player > 1
            || !self.core.chains.chain_solving
        {
            return;
        }
        let Some(link) = self.core.chains.current_chain.last() else {
            return;
        };
        let (effect, chain_id, count) = (link.triggering_effect, link.chain_id, link.chain_count);
        if !args.contains(&effect)
            || self.core.no_candidate_sent == Some(chain_id)
            || !self.player_can_spsummon_any(player)
            || self
                .script_useable_count(
                    player,
                    c::LOCATION_MZONE as u8,
                    player,
                    crate::zones::LOCATION_REASON_TOFIELD,
                    0xff,
                )
                .0
                <= 0
        {
            return;
        }
        self.core.no_candidate_sent = Some(chain_id);
        emit!(self, |w| {
            w.u8(c::MSG_NO_CANDIDATE as u8).u8(count);
        });
    }

    pub(crate) fn script_field_card_at(
        &self,
        player: u8,
        location: u16,
        sequence: u32,
    ) -> Option<CardId> {
        use crate::types::constants as c;
        // `Duel.GetFieldCard` hides cards that are mid-summon.
        Duel::field_card_at(self, player, location, sequence).filter(|id| {
            u64::from(self.cards[id.0 as usize].status)
                & (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP)
                == 0
        })
    }

    pub(crate) fn script_deck_list(&self, player: u8, extra: bool) -> Vec<CardId> {
        Duel::deck_list(self, player, extra)
    }

    /// `Duel.GetMZoneCount`: the monster-zone count as if `exclude` had left the field.
    pub(crate) fn mzone_count_excluding(
        &mut self,
        player: u8,
        exclude: Option<&[CardId]>,
        uplayer: u8,
        reason: u32,
        zone: u32,
    ) -> (i32, u32) {
        let saved = [
            self.field.players[0].used_location,
            self.field.players[1].used_location,
        ];
        if let Some(ex) = exclude {
            let default_loc = if self
                .field
                .is_flag(crate::types::constants::DUEL_3_COLUMNS_FIELD)
            {
                0x1111
            } else {
                0
            };
            for p in 0..2 {
                let mut used = default_loc;
                for (i, slot) in self.field.players[p].mzone.iter().enumerate() {
                    if slot.is_some_and(|c| !ex.contains(&c)) {
                        used |= 1 << i;
                    }
                }
                self.field.players[p].used_location = used | (saved[p] & 0xff00);
            }
        }
        let r = self.useable_count_other(
            None,
            player,
            crate::types::constants::LOCATION_MZONE as u8,
            uplayer,
            reason,
            zone,
        );
        self.field.players[0].used_location = saved[0];
        self.field.players[1].used_location = saved[1];
        r
    }

    pub(crate) fn location_count_fromex(
        &mut self,
        player: u8,
        uplayer: u8,
        exclude: Option<&[CardId]>,
        card: CardId,
        temp: Option<Option<u32>>,
        zone: u32,
    ) -> (i32, u32) {
        use crate::types::constants as k;
        let saved_used = [
            self.field.players[0].used_location,
            self.field.players[1].used_location,
        ];
        let saved_mzone = [self.field.players[0].mzone, self.field.players[1].mzone];
        if let Some(ex) = exclude {
            let default_loc = if self.field.is_flag(k::DUEL_3_COLUMNS_FIELD) {
                0x1111
            } else {
                0
            };
            for p in 0..2 {
                let mut used = default_loc;
                for (i, slot) in saved_mzone[p].iter().enumerate() {
                    if slot.is_some_and(|c| !ex.contains(&c)) {
                        used |= 1 << i;
                    } else {
                        self.field.players[p].mzone[i] = None;
                    }
                }
                self.field.players[p].used_location = used | (saved_used[p] & 0xff00);
            }
        }
        let saved_card = {
            let c = &self.cards[card.0 as usize];
            (c.location, c.data.card_type, c.position)
        };
        if let Some(t) = temp {
            let c = &mut self.cards[card.0 as usize];
            c.location = k::LOCATION_EXTRA as u8;
            if let Some(t) = t {
                c.data.card_type = (k::TYPE_MONSTER as u32) | t;
                c.position = if u64::from(t) & k::TYPE_PENDULUM != 0 {
                    k::POS_FACEUP_DEFENSE
                } else {
                    k::POS_FACEDOWN_DEFENSE
                } as u32;
            }
        }
        let r = self.useable_count_fromex(card, player, uplayer, zone);
        if temp.is_some() {
            let c = &mut self.cards[card.0 as usize];
            (c.location, c.data.card_type, c.position) = saved_card;
        }
        for p in 0..2 {
            self.field.players[p].used_location = saved_used[p];
            self.field.players[p].mzone = saved_mzone[p];
        }
        r
    }

    pub(crate) fn usable_mzone_count(&mut self, player: u8, uplayer: u8, temp: CardId) -> i32 {
        use crate::types::constants as k;
        let (ct1, flag1) = self.tofield_count(
            None,
            player,
            k::LOCATION_MZONE as u8,
            uplayer,
            crate::zones::LOCATION_REASON_TOFIELD,
            0xff,
        );
        let saved = self.cards[temp.0 as usize].location;
        self.cards[temp.0 as usize].location = k::LOCATION_EXTRA as u8;
        let (ct2, flag2) = self.spsummonable_count_fromex(temp, player, uplayer, 0xff);
        self.cards[temp.0 as usize].location = saved;
        let ct3 = (!(flag1 | flag2) & 0x1f).count_ones() as i32;
        let limit = self.mzone_limit(player, uplayer, crate::zones::LOCATION_REASON_TOFIELD);
        (ct1 + ct2 - ct3).min(limit)
    }

    pub(crate) fn script_useable_count(
        &mut self,
        player: u8,
        location: u8,
        uplayer: u8,
        reason: u32,
        zone: u32,
    ) -> (i32, u32) {
        self.useable_count_other(None, player, location, uplayer, reason, zone)
    }

    pub(crate) fn script_draw_cards(&mut self, player: u8, count: u32, reason: u32) {
        let (effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        if let Some(p) = crate::types::Player::from_id(player) {
            Duel::draw_cards(self, effect, reason, reason_player, p, count);
        }
    }

    pub(crate) fn script_pay_lp_cost(&mut self, player: u8, cost: u32) {
        if let Some(p) = crate::types::Player::from_id(player) {
            self.proc
                .emplace(crate::processor::Unit::PayLpCost { player: p, cost });
        }
    }

    pub(crate) fn script_discard_hand(
        &mut self,
        player: u8,
        cards: Vec<CardId>,
        min: u16,
        max: u16,
        reason: u32,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_cards = cards;
        self.proc.emplace(crate::processor::Unit::DiscardHand {
            player: p,
            min,
            max,
            reason,
        });
    }

    /// Upstream: `field::damage` and `field::recover` (`Processors::Damage` / `Processors::Recover`).
    pub(crate) fn script_lp_change(
        &mut self,
        player: u8,
        amount: u32,
        recover: bool,
        reason: u32,
        reason_player: Option<u8>,
        is_step: bool,
    ) {
        let (effect, rp) = (
            self.core.reason_effect,
            reason_player.unwrap_or(self.core.reason_player),
        );
        if let Some(p) = crate::types::Player::from_id(player) {
            self.proc.emplace(crate::processor::Unit::LpChange {
                player: p,
                amount,
                recover,
                reason,
                reason_effect: effect,
                reason_player: rp,
                is_step,
                reflected: false,
                reason_card: None,
            });
        }
    }

    pub(crate) fn players_count(&self, player: u8) -> u32 {
        u32::try_from(
            self.field.players[usize::from(player)]
                .extra_lists_main
                .len()
                + 1,
        )
        .expect("fits")
    }

    pub(crate) fn tag_swap_native(&mut self, player: u8) {
        self.tag_swap(player);
    }

    pub(crate) fn majestic_source_effects(&mut self, card: CardId) -> Vec<crate::ids::EffectId> {
        const FLAG_INITIAL: u32 = 0x1;
        const FLAG2_MAJESTIC_MUST_COPY: u32 = 0x8000_0000;
        let k = &self.cards[card.0 as usize];
        k.effects
            .single
            .0
            .iter()
            .chain(k.effects.field.0.iter())
            .map(|&(_, e)| e)
            .filter(|&e| {
                let d = &self.effects[e.0 as usize];
                (u64::from(d.kind) & 0x7c != 0 || d.flag[1] & FLAG2_MAJESTIC_MUST_COPY != 0)
                    && d.flag[0] & FLAG_INITIAL != 0
            })
            .collect()
    }

    pub(crate) fn majestic_register(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
        reset: u32,
        reset_count: u16,
    ) -> Result<(), String> {
        use crate::types::constants as c;
        const FLAG_INITIAL: u32 = 0x1;
        const FLAG_DELAY: u32 = 0x10;
        {
            let d = &mut self.effects[effect.0 as usize];
            d.owner = Some(card);
            d.flag[0] &= !FLAG_INITIAL;
            d.effect_owner = crate::chain::PLAYER_NONE;
            d.reset_flag = reset;
            d.reset_count = reset_count;
        }
        self.effect_recharge(effect);
        let d = &mut self.effects[effect.0 as usize];
        if u64::from(d.kind) & c::EFFECT_TYPE_TRIGGER_F != 0 {
            d.kind &= !(c::EFFECT_TYPE_TRIGGER_F as u16);
            d.kind |= c::EFFECT_TYPE_TRIGGER_O as u16;
            d.flag[0] |= FLAG_DELAY;
        }
        if u64::from(d.kind) & c::EFFECT_TYPE_QUICK_F != 0 {
            d.kind &= !(c::EFFECT_TYPE_QUICK_F as u16);
            d.kind |= c::EFFECT_TYPE_QUICK_O as u16;
        }
        self.card_add_effect(card, effect).map(|_| ())
    }

    pub(crate) fn card_fusion_check(
        &mut self,
        card: CardId,
        fusion: Option<crate::ids::GroupId>,
        forced: Option<crate::ids::GroupId>,
        chkf: u64,
    ) -> bool {
        !self
            .card_fusion_effects(card, fusion, forced, chkf, true)
            .is_empty()
    }

    pub(crate) fn card_check_fusion_substitute(&mut self, card: CardId, fcard: CardId) -> bool {
        let effects = self.card_filter_effect(
            card,
            crate::types::constants::EFFECT_FUSION_SUBSTITUTE as u32,
            false,
        );
        effects.into_iter().any(|e| {
            self.effects[e.0 as usize].value == 0 || self.effect_get_value(e, Some(fcard), &[]) != 0
        })
    }

    pub(crate) fn card_is_fusion_summonable_card(
        &mut self,
        card: CardId,
        summon_type: u32,
    ) -> bool {
        use crate::effects::CArg;
        use crate::types::constants as c;
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_FUSION == 0 {
            return false;
        }
        let summon_type = summon_type | 0x4300_0000;
        for e in self.card_filter_effect(card, c::EFFECT_SPSUMMON_CONDITION as u32, false) {
            let args = [
                CArg::Effect(self.core.reason_effect),
                CArg::Int(i64::from(self.core.reason_player)),
                CArg::Int(i64::from(summon_type)),
                CArg::Int(0),
                CArg::Int(0),
            ];
            if !self.effect_check_value_condition(e, &args) {
                return false;
            }
        }
        true
    }

    pub(crate) fn queue_select_fusion(
        &mut self,
        player: u8,
        card: CardId,
        fusion: Option<crate::ids::GroupId>,
        forced: Option<crate::ids::GroupId>,
        chkf: u64,
    ) {
        let p = crate::types::Player::from_id(player).expect("a checked player");
        self.proc.emplace(crate::processor::Unit::SelectFusion {
            player: p,
            fusion_materials: fusion,
            chkf,
            forced_materials: forced,
            card,
        });
    }

    pub(crate) fn current_fusion_materials(&self) -> Vec<CardId> {
        self.core.selection.fusion_materials.clone()
    }

    pub(crate) fn rd_complete(&mut self) {
        for unit in std::mem::take(&mut self.core.recover_damage_reserve) {
            self.proc.emplace_at(
                unit,
                crate::processor::Step::index(crate::processor::LpChangeStep::Apply),
            );
        }
    }

    pub(crate) fn script_returns_i32(&self) -> i32 {
        Duel::returns_i32(self)
    }

    pub(crate) fn emit_hint(&mut self, hint_type: u8, player: u8, description: u64) {
        emit!(self, |w| {
            w.u8(c::MSG_HINT as u8)
                .u8(hint_type)
                .u8(player)
                .u64(description);
        });
    }

    pub(crate) fn chain_exists(&self, chain_count: u32) -> bool {
        self.chain_index(chain_count).is_some()
    }

    pub(crate) fn set_operation_info(
        &mut self,
        chain_count: u32,
        category: u64,
        cards: Option<crate::ids::GroupId>,
        count: u8,
        player: u8,
        param: i32,
        possible: bool,
    ) {
        if let Some(i) = self.chain_index(chain_count) {
            let info = crate::chain::OpTarget {
                op_cards: cards,
                op_count: count,
                op_player: player,
                op_param: param,
            };
            let ch = self.chain_at_mut(i);
            if possible {
                &mut ch.possible_opinfos
            } else {
                &mut ch.opinfos
            }
            .insert(category, info);
        }
    }

    pub(crate) fn get_operation_info(
        &self,
        chain_count: u32,
        category: u64,
        possible: bool,
    ) -> Option<Option<(Option<crate::ids::GroupId>, u8, u8, i32)>> {
        let i = self.chain_index(chain_count)?;
        let ch = self.chain_at(i);
        Some(
            if possible {
                &ch.possible_opinfos
            } else {
                &ch.opinfos
            }
            .get(&category)
            .map(|o| (o.op_cards, o.op_count, o.op_player, o.op_param)),
        )
    }

    pub(crate) fn clear_operation_info(&mut self, chain_count: u32) {
        if let Some(i) = self.chain_index(chain_count) {
            self.chain_at_mut(i).opinfos.clear();
        }
    }

    pub(crate) fn can_be_effect_target_by(
        &mut self,
        card: CardId,
        effect: Option<crate::ids::EffectId>,
    ) -> bool {
        Duel::card_can_be_effect_target_by(self, card, effect)
    }

    /// `card::is_destructable` (`effect` is `None`) / `is_destructable_by_effect`.
    pub(crate) fn card_destructable(
        &mut self,
        card: CardId,
        effect: Option<crate::ids::EffectId>,
    ) -> Option<bool> {
        use crate::types::constants as c;
        let Some(e) = effect else {
            let k = &self.cards[card.0 as usize];
            // no Xyz overlays exist yet, so `overlay_target` is always empty
            return Some(u64::from(k.location) & (c::LOCATION_GRAVE | c::LOCATION_REMOVED) == 0);
        };
        let player = self.core.reason_player;
        Some(self.card_is_destructable_by_effect(card, e, player))
    }

    pub(crate) fn can_be_effect_target(&mut self, card: CardId) -> bool {
        Duel::card_can_be_effect_target(self, card)
    }

    pub(crate) fn start_select_cards(
        &mut self,
        player: u8,
        cancelable: bool,
        min: u16,
        max: u16,
        cards: Vec<CardId>,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_cards = cards;
        // upstream narrows `min` and `max` to `uint8_t` in the unit
        self.proc.emplace(crate::processor::Unit::SelectCard {
            player: p,
            cancelable,
            min: min as u8,
            max: max as u8,
        });
    }

    pub(crate) fn must_select_cards(&self) -> Vec<CardId> {
        self.core.selection.must_select_cards.clone()
    }

    pub(crate) fn set_must_select_cards(&mut self, cards: Vec<CardId>) {
        self.core.selection.must_select_cards = cards;
    }

    pub(crate) fn start_select_sum(
        &mut self,
        player: u8,
        acc: u32,
        min: i32,
        max: i32,
        cards: Vec<(CardId, u32)>,
        mcount: usize,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.sum_params = cards.iter().copied().collect();
        self.core.selection.select_cards = cards.into_iter().skip(mcount).map(|(c, _)| c).collect();
        self.proc.emplace(crate::processor::Unit::SelectSum {
            player: p,
            acc,
            min,
            max,
        });
    }

    pub(crate) fn return_cards(&self) -> (bool, Vec<CardId>) {
        (self.return_cards.canceled, self.return_cards.list.clone())
    }

    pub(crate) fn add_chain_targets(
        &mut self,
        cards: &[CardId],
        one_message: bool,
        group: bool,
    ) -> Option<Option<crate::ids::GroupId>> {
        Duel::chain_add_targets(self, cards, one_message, group)
    }

    pub(crate) fn chain_target_cards(&self) -> Option<Vec<CardId>> {
        let ch = self.chain_at(self.chain_index(0)?);
        Some(
            ch.target_cards
                .map(|g| self.groups[g.0 as usize].container.clone())
                .unwrap_or_default(),
        )
    }

    pub(crate) fn set_chain_target_value(&mut self, param: bool, value: i32) {
        if let Some(i) = self.chain_index(0) {
            let ch = self.chain_at_mut(i);
            if param {
                ch.target_param = value;
            } else {
                ch.target_player = value as u8;
            }
        }
    }

    /// Upstream: `card::is_has_relation` (the chain overload).
    pub(crate) fn card_has_relation(
        &self,
        card: CardId,
        effect: Option<crate::ids::EffectId>,
        chain_count: u8,
    ) -> bool {
        let k = &self.cards[card.0 as usize];
        if let Some(e) = effect {
            return k.relate_effect.iter().any(|&(x, _)| x == e);
        }
        let n = self.core.chains.current_chain.len();
        let ct = if usize::from(chain_count) > n || chain_count < 1 {
            n
        } else {
            usize::from(chain_count)
        };
        let ch = &self.core.chains.current_chain[ct - 1]; // upstream indexes an empty chain here (undefined behaviour)
        k.relate_effect
            .contains(&(ch.triggering_effect, ch.chain_id))
    }

    pub(crate) fn chain_info(
        &mut self,
        chain_count: u8,
        flag: i64,
    ) -> crate::script::lua::ChainInfo {
        use crate::script::lua::ChainInfo as I;
        use crate::types::constants as c;
        let Some(i) = self.chain_index(u32::from(chain_count)) else {
            return I::Invalid;
        };
        let ch = self.chain_at(i);
        let loc = u64::from(ch.triggering_location);
        let card_type = u64::from(self.effects[ch.triggering_effect.0 as usize].card_type);
        let st = &ch.state;
        match flag {
            1 => I::Effect(Some(ch.triggering_effect)),
            2 => I::Int(i64::from(ch.triggering_player)),
            3 => I::Int(i64::from(ch.triggering_controler)),
            4 => I::Int(
                (loc & !(c::LOCATION_STZONE | c::LOCATION_MMZONE | c::LOCATION_EMZONE)) as i64,
            ),
            5 => I::Int((loc & !(c::LOCATION_MZONE | c::LOCATION_SZONE)) as i64),
            6 => I::Int(i64::from(ch.triggering_sequence)),
            7 => {
                if self.field.is_flag(c::DUEL_3_COLUMNS_FIELD) || loc & c::LOCATION_PZONE != 0 {
                    I::Unsupported
                } else if loc & c::LOCATION_FZONE != 0 {
                    I::Int(0)
                } else if loc & c::LOCATION_EMZONE != 0 {
                    I::Int(i64::from(ch.triggering_sequence) - 5)
                } else {
                    I::Int(i64::from(ch.triggering_sequence))
                }
            }
            8 => I::Group(ch.target_cards),
            9 => I::Int(i64::from(ch.target_player)),
            10 => I::Int(i64::from(ch.target_param)),
            11 => I::Effect(ch.disable_reason),
            12 => I::Int(i64::from(ch.disable_player)),
            13 => I::Int(i64::from(ch.chain_id)),
            14 => {
                let t = card_type & (c::TYPE_MONSTER | c::TYPE_SPELL | c::TYPE_TRAP);
                I::Int(if t == c::TYPE_TRAP | c::TYPE_MONSTER {
                    c::TYPE_MONSTER as i64
                } else {
                    t as i64
                })
            }
            15 => I::Int(card_type as i64),
            16 => I::Int(i64::from(ch.triggering_position)),
            17 => I::Int(i64::from(st.code)),
            18 => I::Int(i64::from(st.code2)),
            19 => I::Int(i64::from(st.card_type)),
            20 => I::Int(i64::from(st.level)),
            21 => I::Int(i64::from(st.rank)),
            22 => I::Int(i64::from(st.attribute)),
            23 => I::Int(st.race as i64),
            24 => I::Int(i64::from(st.attack)),
            25 => I::Int(i64::from(st.defense)),
            26 => I::Int(i64::from(ch.triggering_status)),
            27 => I::Int(i64::from(ch.triggering_summon.1)),
            28 => I::Int(i64::from(ch.triggering_summon.0)),
            29 => I::Bool(ch.triggering_summon.2),
            30 => I::Setcodes(st.setcodes.clone()),
            31 => I::Int(i64::from(st.link)),
            32 => I::Int(i64::from(st.lscale)),
            33 => I::Int(i64::from(st.rscale)),
            _ => I::Invalid,
        }
    }

    pub(crate) fn start_select_yes_no(
        &mut self,
        player: u8,
        description: u64,
        card: Option<CardId>,
    ) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        let unit = match card {
            Some(card) => crate::processor::Unit::SelectEffectYesNo {
                player: p,
                description,
                card,
            },
            None => crate::processor::Unit::SelectYesNo {
                player: p,
                description,
            },
        };
        self.proc.emplace(unit);
    }

    /// Upstream: `field::swap_deck_and_grave`.
    pub(crate) fn swap_deck_and_grave(&mut self, player: u8) {
        use crate::types::constants as c;
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        let pi = usize::from(player);
        let in_chain = !self.core.chains.current_chain.is_empty();
        let grave = self.field.players[pi].grave.clone();
        let main = self.field.players[pi].main.clone();
        for (list, loc) in [(&grave, c::LOCATION_GRAVE), (&main, c::LOCATION_DECK)] {
            for &id in list {
                if in_chain && !self.core.chains.just_sent_cards.contains(&id) {
                    self.core.chains.just_sent_cards.push(id);
                }
                let k = &mut self.cards[id.0 as usize];
                k.previous.location = loc as u8;
                k.previous.sequence = k.sequence;
                self.card_enable_field_effect(id, false);
                self.card_cancel_field_effect(id);
            }
        }
        {
            let pf = &mut self.field.players[pi];
            std::mem::swap(&mut pf.grave, &mut pf.main);
        }
        let ed_types = self.field.extra_deck_types();
        let mut ex: Vec<CardId> = Vec::new();
        let mut bits: Vec<u8> = Vec::new();
        let mut kept: Vec<CardId> = Vec::new();
        for (i, &id) in self.field.players[pi].main.iter().enumerate() {
            if bits.len() < i / 8 + 1 {
                bits.resize(i / 8 + 1, 0);
            }
            if self.cards[id.0 as usize].is_extra_deck_monster(ed_types) {
                bits[i / 8] |= 1 << (i % 8);
                ex.push(id);
            } else {
                kept.push(id);
            }
        }
        self.field.players[pi].main = kept;
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        let grave = self.field.players[pi].grave.clone();
        let main = self.field.players[pi].main.clone();
        let rpn = rp;
        let reasoned = |this: &mut Self, id: CardId, loc: u64, pos: u64| {
            let k = &mut this.cards[id.0 as usize];
            k.position = pos as u32;
            k.location = loc as u8;
            k.reason = c::REASON_EFFECT as u32;
            k.reason_effect = re;
            k.reason_player = rp;
        };
        for &id in &grave {
            reasoned(self, id, c::LOCATION_GRAVE, c::POS_FACEUP);
            let _ = self.card_apply_field_effect(id);
            self.card_enable_field_effect(id, true);
            self.card_reset(id, c::RESET_TOGRAVE as u32, c::RESET_EVENT as u32);
        }
        for &id in &main {
            reasoned(self, id, c::LOCATION_DECK, c::POS_FACEDOWN_DEFENSE);
            let _ = self.card_apply_field_effect(id);
            self.card_enable_field_effect(id, true);
            self.card_reset(id, c::RESET_TODECK as u32, c::RESET_EVENT as u32);
            self.raise_single_event(id, None, c::EVENT_LEAVE_GRAVE as u32, re, 0, rpn, 0, 0);
        }
        for &id in &ex {
            reasoned(self, id, c::LOCATION_EXTRA, c::POS_FACEDOWN_DEFENSE);
            let _ = self.card_apply_field_effect(id);
            self.card_enable_field_effect(id, true);
            self.card_reset(id, c::RESET_TODECK as u32, c::RESET_EVENT as u32);
            self.raise_single_event(id, None, c::EVENT_LEAVE_GRAVE as u32, re, 0, rpn, 0, 0);
        }
        let epc = self.field.players[pi].extra_p_count as usize;
        let ex_before = (self.field.players[pi].extra.len() - epc) as u32;
        {
            let extra = &mut self.field.players[pi].extra;
            let at = extra.len() - epc;
            extra.splice(at..at, ex.iter().copied());
        }
        self.field
            .reset_sequence(&mut self.cards, p, crate::field::GRAVE);
        self.field
            .reset_sequence(&mut self.cards, p, crate::field::EXTRA);
        emit!(self, |w| {
            w.u8(c::MSG_SWAP_GRAVE_DECK as u8)
                .u8(player)
                .u32(ex_before)
                .u32(bits.len() as u32);
            for b in &bits {
                w.u8(*b);
            }
        });
        self.shuffle_deck(p);
        if !main.is_empty() || !ex.is_empty() {
            let mut all = ex.clone();
            all.extend(main.iter().copied());
            self.raise_event_cards(Some(all), c::EVENT_LEAVE_GRAVE as u32, re, 0, rpn, 0, 0);
            self.process_single_event();
            self.process_instant_event();
        }
    }

    pub(crate) fn shuffle_set_cards(&mut self, group: crate::ids::GroupId) {
        use crate::types::constants as c;
        let cards = self.group_cards(group);
        if cards.is_empty() || cards.len() > 5 {
            return;
        }
        let first = &self.cards[cards[0].0 as usize];
        let loc = first.location;
        let Some(tp) = first.controller else { return };
        if u64::from(loc) != c::LOCATION_MZONE && u64::from(loc) != c::LOCATION_SZONE {
            return;
        }
        for id in &cards {
            let k = &self.cards[id.0 as usize];
            if k.location != loc
                || k.position as u64 & c::POS_FACEUP != 0
                || k.sequence > 4
                || k.controller != Some(tp)
            {
                return;
            }
        }
        let mut ms = cards.clone();
        let seq: Vec<u32> = cards
            .iter()
            .map(|id| self.cards[id.0 as usize].sequence)
            .collect();
        for i in (1..ms.len()).rev() {
            let s = self.rng.next_in_range(0, i32::try_from(i).expect("small"));
            ms.swap(i, usize::try_from(s).expect("in range"));
        }
        let mzone = u64::from(loc) == c::LOCATION_MZONE;
        let before: Vec<Card> = cards
            .iter()
            .map(|id| self.cards[id.0 as usize].clone())
            .collect();
        let pi = usize::from(tp.id());
        for (i, id) in ms.iter().enumerate() {
            let pf = &mut self.field.players[pi];
            let slots: &mut [Option<CardId>] = if mzone { &mut pf.mzone } else { &mut pf.szone };
            slots[seq[i] as usize] = Some(*id);
            self.cards[id.0 as usize].sequence = seq[i];
            let (re, r, rp) = {
                let k = &self.cards[id.0 as usize];
                (k.reason_effect, k.reason, k.reason_player)
            };
            self.raise_single_event(*id, None, c::EVENT_MOVE as u32, re, r, rp, tp.id(), 0);
        }
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        self.raise_event_cards(
            Some(cards.clone()),
            c::EVENT_MOVE as u32,
            re,
            0,
            rp,
            tp.id(),
            0,
        );
        self.process_single_event();
        self.process_instant_event();
        // only an Xyz monster with materials reveals its new place; every other trailing entry is the empty location
        emit!(self, |w| {
            w.u8(c::MSG_SHUFFLE_SET_CARD as u8)
                .u8(loc)
                .u8(before.len() as u8);
            for k in &before {
                k.write_info_location(w);
            }
            for id in &cards {
                let k = &self.cards[id.0 as usize];
                if k.xyz_materials.is_empty() {
                    w.u8(0).u8(0).u32(0).u32(0);
                } else {
                    k.write_info_location(w);
                }
            }
        });
    }

    pub(crate) fn swap_sequence(&mut self, card1: CardId, card2: CardId) {
        use crate::types::constants as c;
        let (k1, k2) = (&self.cards[card1.0 as usize], &self.cards[card2.0 as usize]);
        let (Some(p1), Some(p2)) = (k1.controller, k2.controller) else {
            return;
        };
        let (l1, l2) = (k1.location, k2.location);
        if p1 != p2
            || u64::from(l1) != c::LOCATION_MZONE && u64::from(l1) != c::LOCATION_SZONE
            || l1 != l2
        {
            return;
        }
        let re = self.core.reason_effect;
        if !self.card_is_affected_by(card1, re) || !self.card_is_affected_by(card2, re) {
            return;
        }
        let (k1, k2) = (&self.cards[card1.0 as usize], &self.cards[card2.0 as usize]);
        let (s1, s2) = (k1.sequence, k2.sequence);
        // `field::swap_card` refuses a card swapped with itself
        if s1 != s2 {
            let (before1, before2) = (k1.clone(), k2.clone());
            let pi = usize::from(p1.id());
            let mzone = u64::from(l1) == c::LOCATION_MZONE;
            {
                let pf = &mut self.field.players[pi];
                let slots: &mut [Option<CardId>] =
                    if mzone { &mut pf.mzone } else { &mut pf.szone };
                slots[s1 as usize] = Some(card2);
                slots[s2 as usize] = Some(card1);
            }
            for (id, prev, seq) in [(card1, &before1, s2), (card2, &before2, s1)] {
                let k = &mut self.cards[id.0 as usize];
                k.previous.controller = prev.controller;
                k.previous.location = prev.location;
                k.previous.sequence = prev.sequence;
                k.previous.position = prev.position;
                k.sequence = seq;
            }
            emit_swap(self, &before1, &before2);
        }
        let rp = self.core.reason_player;
        self.raise_single_event(card1, None, c::EVENT_MOVE as u32, re, 0, rp, p1.id(), 0);
        self.raise_single_event(card2, None, c::EVENT_MOVE as u32, re, 0, rp, p1.id(), 0);
        self.raise_event_cards(
            Some(vec![card1, card2]),
            c::EVENT_MOVE as u32,
            re,
            0,
            rp,
            p1.id(),
            0,
        );
        self.process_single_event();
        self.process_instant_event();
    }

    pub(crate) fn move_to_field_lua(
        &mut self,
        card: CardId,
        move_player: u8,
        player: u8,
        destination: u16,
        positions: u8,
        enable: bool,
        zone: u32,
    ) -> Result<(), String> {
        let (Some(mp), Some(p)) = (
            crate::types::Player::from_id(move_player),
            crate::types::Player::from_id(player),
        ) else {
            return Err("invalid player".into());
        };
        // upstream does both before `move_to_field` decides whether anything moves
        self.card_enable_field_effect(card, false);
        self.adjust_instant();
        self.move_to_field_symbolic(card, mp, p, destination, u32::from(positions), enable, zone)
    }

    pub(crate) fn card_scale(&mut self, card: CardId, left: bool) -> u32 {
        self.card_get_scale(card, left)
    }

    pub(crate) fn card_data_of_card_code(&self, card: CardId) -> u32 {
        self.cards[card.0 as usize].data.code
    }

    pub(crate) fn last_return_value(&self) -> i32 {
        self.returns_i32()
    }

    pub(crate) fn last_return_bool(&self) -> bool {
        self.returns_i32() != 0
    }

    pub(crate) fn move_sequence(
        &mut self,
        card: CardId,
        seq: u8,
        location: Option<u16>,
    ) -> Result<bool, String> {
        use crate::types::constants as c;
        let k = &self.cards[card.0 as usize];
        let cur_loc = u16::from(k.location);
        let Some(player) = k.controller else {
            return Err("The new location doesn't match the current one".into());
        };
        let mut location = location.unwrap_or(cur_loc);
        let (mut pzone, mut fzone) = (false, false);
        if u64::from(location) == c::LOCATION_PZONE {
            if !self.field.is_flag(c::DUEL_PZONE) {
                return Err("LOCATION_PZONE passed with pendulum zones disabled".into());
            }
            pzone = true;
            location = c::LOCATION_SZONE as u16;
        } else if u64::from(location) == c::LOCATION_FZONE {
            fzone = true;
            location = c::LOCATION_SZONE as u16;
        }
        if location != cur_loc {
            return Err("The new location doesn't match the current one".into());
        }
        let mut seq = u32::from(seq);
        if pzone {
            if seq > 1 {
                return Err("Invalid sequence".into());
            }
            seq = self.field.pzone_index(seq) as u32;
        } else if fzone {
            if seq != 0 {
                return Err("Invalid sequence".into());
            }
            seq = 5;
        } else if u64::from(location) == c::LOCATION_MZONE && self.field.is_flag(c::DUEL_EMZONE) {
            if seq > 6 {
                return Err("Invalid sequence".into());
            }
        } else if (u64::from(location) == c::LOCATION_MZONE
            || u64::from(location) == c::LOCATION_SZONE)
            && seq > 4
        {
            return Err("Invalid sequence".into());
        }
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        if !self.card_is_affected_by(card, re) {
            return Ok(false);
        }
        let before = self.cards[card.0 as usize].clone();
        self.begin_msg(); // upstream creates `MSG_MOVE` here and fills the destination in afterwards
        if !self.move_card_pz(player, card, location as u8, seq, pzone) {
            return Ok(false);
        }
        if before.pzone != pzone {
            let after = &self.cards[card.0 as usize];
            emit(&mut self.out, |w| {
                w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                before.write_info_location(w);
                after.write_info_location(w);
                w.u32(after.reason);
            });
        }
        self.raise_single_event(card, None, c::EVENT_MOVE as u32, re, 0, rp, player.id(), 0);
        self.raise_event(Some(card), c::EVENT_MOVE as u32, re, 0, rp, player.id(), 0);
        self.process_single_event();
        self.process_instant_event();
        Ok(true)
    }

    pub(crate) fn raise_event_lua(
        &mut self,
        cards: Vec<CardId>,
        code: u32,
        effect: Option<crate::ids::EffectId>,
        reason: u32,
        rp: u8,
        ep: u8,
        ev: u32,
    ) {
        self.raise_event_cards(Some(cards), code, effect, reason, rp, ep, ev);
        self.process_instant_event();
    }

    pub(crate) fn raise_single_event_lua(
        &mut self,
        card: CardId,
        code: u32,
        effect: Option<crate::ids::EffectId>,
        reason: u32,
        rp: u8,
        ep: u8,
        ev: u32,
    ) {
        self.raise_single_event(card, None, code, effect, reason, rp, ep, ev);
        self.process_single_event();
    }

    pub(crate) fn check_event(&self, code: u32) -> Option<crate::chain::TEvent> {
        self.events
            .point_event
            .iter()
            .chain(self.events.instant_event.iter())
            .find(|e| e.event_code == code)
            .cloned()
    }

    pub(crate) fn script_toss_coin(&mut self, player: u8, count: u8) {
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace(crate::processor::Unit::TossCoin {
            reason_effect: re,
            reason_player: rp,
            player,
            count,
        });
    }

    pub(crate) fn script_toss_dice(&mut self, player: u8, count1: u8, count2: u8) {
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace(crate::processor::Unit::TossDice {
            reason_effect: re,
            reason_player: rp,
            player,
            count1,
            count2,
        });
    }

    pub(crate) fn coin_results(&self) -> Vec<bool> {
        self.core.selection.coin_results.clone()
    }

    pub(crate) fn set_coin_results(&mut self, results: Vec<bool>) {
        self.core.selection.coin_results = results;
    }

    pub(crate) fn set_dice_results(&mut self, results: Vec<u8>) {
        self.core.selection.dice_results = results;
    }

    pub(crate) fn dice_results(&self) -> Vec<u8> {
        self.core.selection.dice_results.clone()
    }

    pub(crate) fn script_sort_deck(
        &mut self,
        sort_player: u8,
        target_player: u8,
        count: u16,
        bottom: bool,
    ) {
        let (Some(sp), Some(tp)) = (
            crate::types::Player::from_id(sort_player),
            crate::types::Player::from_id(target_player),
        ) else {
            return;
        };
        self.proc.emplace(crate::processor::Unit::SortDeck {
            sort_player: sp,
            target_player: tp,
            count,
            bottom,
        });
    }

    pub(crate) fn start_select_option(&mut self, player: u8, options: Vec<u64>) {
        let Some(p) = crate::types::Player::from_id(player) else {
            return;
        };
        self.core.selection.select_options = options;
        self.proc
            .emplace(crate::processor::Unit::SelectOption { player: p });
    }

    pub(crate) fn select_option_chosen(&self) -> (i32, Option<u64>) {
        let r = self.returns_i32();
        (
            r,
            usize::try_from(r)
                .ok()
                .and_then(|i| self.core.selection.select_options.get(i).copied()),
        )
    }

    pub(crate) fn last_answer(&self) -> i32 {
        self.returns_i32()
    }

    pub(crate) fn confirm_cards(&mut self, player: u8, cards: Vec<CardId>) {
        use crate::types::constants as c;
        let reason = if self.core.chains.chain_solving {
            c::REASON_EFFECT as u32
        } else {
            c::REASON_COST as u32
        };
        let trigeff = self.core.reason_effect;
        let rp = self.core.reason_player;
        let revealing = 1 - player;
        let was_during_to_hand = self
            .events
            .point_event
            .iter()
            .chain(self.events.instant_event.iter())
            .any(|e| e.event_code == c::EVENT_TO_HAND as u32);
        {
            let list: Vec<(u32, u8, u8, u32)> = cards
                .iter()
                .map(|&id| {
                    let k = &self.cards[id.0 as usize];
                    (
                        k.data.code,
                        k.controller.map_or(2, |p| p.id()),
                        k.location,
                        k.sequence,
                    )
                })
                .collect();
            emit!(self, |w| {
                w.u8(c::MSG_CONFIRM_CARDS as u8)
                    .u8(player)
                    .u32(u32::try_from(list.len()).unwrap_or(u32::MAX));
                for (code, ctl, loc, seq) in list {
                    w.u32(code).u8(ctl).u8(loc).u32(seq);
                }
            });
        }
        let mut hand = Vec::new();
        for &id in &cards {
            self.raise_single_event(
                id,
                None,
                c::EVENT_CONFIRM as u32,
                trigeff,
                reason,
                rp,
                revealing,
                0,
            );
            if was_during_to_hand
                && u64::from(self.cards[id.0 as usize].location) == c::LOCATION_HAND
            {
                self.raise_single_event(
                    id,
                    None,
                    c::EVENT_TOHAND_CONFIRM as u32,
                    trigeff,
                    reason,
                    rp,
                    revealing,
                    0,
                );
                hand.push(id);
            }
        }
        self.raise_event_cards(
            Some(cards),
            c::EVENT_CONFIRM as u32,
            trigeff,
            reason,
            rp,
            revealing,
            0,
        );
        if !hand.is_empty() {
            self.raise_event_cards(
                Some(hand),
                c::EVENT_TOHAND_CONFIRM as u32,
                trigeff,
                reason,
                rp,
                revealing,
                0,
            );
        }
        self.process_single_event();
        self.process_instant_event();
    }

    pub(crate) fn script_break_effect(&mut self) {
        Self::break_effect(self, true);
        self.raise_event(
            None,
            crate::types::constants::EVENT_BREAK_EFFECT as u32,
            None,
            0,
            crate::chain::PLAYER_NONE,
            crate::chain::PLAYER_NONE,
            0,
        );
        self.process_instant_event();
    }

    pub(crate) fn send_to(
        &mut self,
        cards: Vec<CardId>,
        destination: u8,
        reason: u32,
        player: u8,
        sequence: u32,
        position: u32,
        reason_player: Option<u8>,
    ) {
        let rp = reason_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        self.send_to_cards(
            cards,
            effect,
            reason,
            crate::types::Player::from_id(rp),
            crate::types::Player::from_id(player),
            destination,
            sequence,
            position,
            false,
        );
    }

    pub(crate) fn destroy(
        &mut self,
        cards: Vec<CardId>,
        reason: u32,
        dest: u16,
        reason_player: Option<u8>,
    ) {
        let rp = reason_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        self.destroy_cards(cards, effect, reason, rp, dest);
    }

    pub(crate) fn script_send_to_grave(
        &mut self,
        cards: Vec<CardId>,
        reason: u32,
        player: u8,
        reason_player: Option<u8>,
    ) {
        let rp = reason_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        self.send_to_grave_by(
            cards,
            effect,
            reason,
            crate::types::Player::from_id(rp),
            crate::types::Player::from_id(player),
        );
    }

    pub(crate) fn current_chain_count(&self, real: bool) -> i32 {
        if real {
            self.core.chains.real_chain_count
        } else {
            i32::try_from(self.core.chains.current_chain.len()).unwrap_or(i32::MAX)
        }
    }

    pub(crate) fn reason_player(&self) -> u8 {
        self.core.reason_player
    }

    pub(crate) fn note_unported(&mut self, name: &str) {
        if !self.unported_calls.iter().any(|n| n == name) {
            self.unported_calls.push(name.to_owned());
        }
    }

    pub(crate) fn push_reseted_effect(&mut self, effect: crate::ids::EffectId) {
        self.field.effects.reseted.push(effect);
    }

    pub(crate) fn temp_card(&self) -> Option<CardId> {
        self.core.adjust.temp_card
    }

    pub(crate) fn next_card_id(&self) -> CardId {
        CardId(u32::try_from(self.cards.len()).expect("card count fits u32"))
    }

    pub(crate) fn add_temp_card(&mut self, handle: crate::script::lua::ObjHandle) -> CardId {
        let id = self.next_card_id();
        let mut card = Card::new(CardData::default(), Player::One);
        card.lua = handle;
        self.cards.push(card);
        self.core.adjust.temp_card = Some(id);
        id
    }

    pub(crate) fn duel_flags(&self) -> u64 {
        self.field.options
    }

    pub(crate) fn card_able_to(
        &mut self,
        card: CardId,
        to: crate::script::lua::SendTo,
        player: Option<u8>,
        pos: u32,
    ) -> Option<bool> {
        use crate::script::lua::SendTo;
        let kind = match to {
            SendTo::Hand => 1,
            SendTo::Grave => 0,
            SendTo::Remove => 4,
        };
        Some(self.card_able_to_args(
            card,
            kind,
            player,
            pos,
            crate::types::constants::REASON_EFFECT as u32,
            None,
        ))
    }

    /// `Card:IsAbleToX(...)` with every argument: `kind` is 0 Grave, 1 Hand, 2 Deck, 3 Extra, 4 Remove.
    /// Upstream: `card::is_capable_send_to_hand`, `card::is_capable_send_to_extra` (through `card_capable_send_to`).
    pub(crate) fn card_able_to_args(
        &mut self,
        card: CardId,
        kind: u8,
        player: Option<u8>,
        pos: u32,
        reason: u32,
        re: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::processor::restrict::Dest;
        let p = player.unwrap_or(self.core.reason_player);
        match kind {
            0 => self.card_capable_send_to(Dest::Grave, card, p, reason, re),
            1 => self.card_capable_send_to(Dest::Hand, card, p, reason, re),
            2 => self.card_capable_send_to(Dest::Deck, card, p, reason, re),
            3 => self.card_capable_send_to(Dest::Extra, card, p, reason, re),
            _ => self.card_removeable(card, p, pos, reason, re),
        }
    }

    /// `card::is_capable_send_to_deck` / `is_capable_send_to_extra`. `None` when an
    /// `EFFECT_CANNOT_TO_DECK` effect exists (card or player level; their value functions are not ported).
    pub(crate) fn is_environment(&mut self, code: u32, player: u8, loc: u16) -> Option<bool> {
        use crate::types::constants as c;
        let enabled = |d: &Self, id: Option<CardId>| -> Option<CardId> {
            id.filter(|i| {
                let k = &d.cards[i.0 as usize];
                u64::from(k.position) & c::POS_FACEUP != 0
                    && k.status & c::STATUS_EFFECT_ENABLED as u32 != 0
            })
        };
        let loc = u64::from(loc);
        let players: Vec<u8> = (0..2u8).filter(|&p| player == p || player == 3).collect();
        let mut fzone_enabled = false;
        for p in 0..2usize {
            if enabled(self, self.field.players[p].szone[5]).is_some() {
                fzone_enabled = true;
            }
        }
        for &p in &players {
            let pi = usize::from(p);
            if loc & c::LOCATION_FZONE != 0 {
                if let Some(i) = enabled(self, self.field.players[pi].szone[5]) {
                    if self.card_get_code(i) == code {
                        return Some(true);
                    }
                }
            }
            if loc & c::LOCATION_SZONE != 0 {
                for s in 0..8 {
                    if let Some(i) = enabled(self, self.field.players[pi].szone[s]) {
                        if self.card_get_code(i) == code {
                            return Some(true);
                        }
                    }
                }
            }
            if loc & c::LOCATION_MZONE != 0 {
                for s in 0..7 {
                    if let Some(i) = enabled(self, self.field.players[pi].mzone[s]) {
                        if self.card_get_code(i) == code {
                            return Some(true);
                        }
                    }
                }
            }
        }
        if loc & (c::LOCATION_FZONE | c::LOCATION_SZONE) != 0 && !fzone_enabled {
            if let Some(&e) = self
                .filter_field_effect(c::EFFECT_CHANGE_ENVIRONMENT)
                .last()
            {
                let owner = self.effect_handler_player(e);
                if (player == 3 || player == owner)
                    && i64::from(code) == i64::from(self.effect_get_value(e, None, &[]) as u32)
                {
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    /// Upstream: `card::is_capable_turn_set(playerid)`: `player` is the one who would turn the card face-down.
    pub(crate) fn card_can_turn_set(&mut self, card: CardId, player: u8) -> bool {
        use crate::types::constants as c;
        let k = &self.cards[card.0 as usize];
        let t = k.data.card_type;
        if t & c::TYPE_TOKEN as u32 != 0
            || (t & c::TYPE_LINK as u32 != 0 && t & c::TYPE_MONSTER as u32 != 0)
            || u64::from(k.position) & c::POS_FACEDOWN != 0
        {
            return false;
        }
        self.card_is_affected_by_effect(card, c::EFFECT_CANNOT_TURN_SET as u32)
            .is_none()
            && self
                .is_player_affected_by_effect(player, c::EFFECT_CANNOT_TURN_SET)
                .is_none()
    }

    /// Upstream: `card::is_capable_change_position_by_effect`.
    pub(crate) fn card_can_change_position_by_effect(&self, card: CardId) -> bool {
        use crate::types::constants as c;
        let t = self.cards[card.0 as usize].data.card_type;
        !(t & c::TYPE_LINK as u32 != 0 && t & c::TYPE_MONSTER as u32 != 0)
    }

    pub(crate) fn card_discardable(
        &mut self,
        card: CardId,
        reason: u32,
        player: Option<u8>,
    ) -> Option<bool> {
        use crate::types::constants as c;
        if reason == c::REASON_COST as u32
            && !self
                .card_filter_effect(card, c::EFFECT_CANNOT_USE_AS_COST as u32, false)
                .is_empty()
        {
            return Some(false);
        }
        if u64::from(self.cards[card.0 as usize].location) != c::LOCATION_HAND {
            return Some(false);
        }
        let p = player.unwrap_or(self.core.reason_player);
        if p < 2 {
            let reason_effect = self.core.reason_effect;
            return Some(self.player_can_discard_hand(p, card, reason_effect, reason));
        }
        Some(true)
    }

    /// `Card:IsAbleToGraveAsCost` and `Card:IsAbleToRemoveAsCost`: `card::is_capable_cost_to_grave` and
    /// `card::is_removeable_as_cost`.
    pub(crate) fn card_able_to_cost(
        &mut self,
        card: CardId,
        to: crate::script::lua::SendTo,
        player: Option<u8>,
        pos: u32,
        re: Option<crate::ids::EffectId>,
    ) -> bool {
        use crate::processor::restrict::Dest;
        use crate::script::lua::SendTo;
        let dest = match to {
            SendTo::Grave => Dest::Grave,
            SendTo::Remove => Dest::Remove,
            SendTo::Hand => Dest::Hand,
        };
        let p = player.unwrap_or(self.core.reason_player);
        self.card_capable_cost_to(dest, card, p, pos, re)
    }

    pub(crate) fn change_positions(&mut self, cards: Vec<CardId>, positions: [u8; 4], flag: u32) {
        use crate::types::constants as c;
        let [au, ad, du, dd] = positions.map(u32::from);
        let targets = cards
            .into_iter()
            .map(|id| {
                let pos = u64::from(self.cards[id.0 as usize].position);
                let param = if pos == c::POS_FACEUP_ATTACK {
                    au
                } else if pos == c::POS_FACEDOWN_DEFENSE {
                    dd
                } else if pos == c::POS_FACEUP_DEFENSE {
                    du
                } else {
                    ad
                };
                (id, param | flag)
            })
            .collect();
        let (effect, rp) = (self.core.reason_effect, self.core.reason_player);
        self.change_position_effect(targets, effect, rp, true);
    }

    pub(crate) fn send_to_any(
        &mut self,
        cards: Vec<CardId>,
        destination: u8,
        reason: u32,
        player: u8,
        sequence: u32,
        position: u32,
        reason_player: Option<u8>,
    ) {
        let rp = reason_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        self.send_to_cards(
            cards,
            effect,
            reason,
            crate::types::Player::from_id(rp),
            crate::types::Player::from_id(player),
            destination,
            sequence,
            position,
            true,
        );
    }

    pub(crate) fn remove_cards(&mut self, cards: Vec<CardId>) {
        use crate::types::constants as c;
        let chunks: Vec<&[CardId]> = cards.chunks(255).collect();
        for chunk in chunks {
            let infos: Vec<_> = chunk
                .iter()
                .map(|id| self.cards[id.0 as usize].clone())
                .collect();
            emit!(self, |w| {
                w.u8(c::MSG_REMOVE_CARDS as u8).u32(infos.len() as u32);
                for k in &infos {
                    k.write_info_location(w);
                }
            });
            for &id in chunk {
                self.card_enable_field_effect(id, false);
                self.card_cancel_field_effect(id);
            }
        }
        for id in cards {
            self.unplace_card(id);
        }
    }

    pub(crate) fn random_in_range(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng.next_in_range(lo, hi)
    }

    pub(crate) fn location_useable(&self, player: u8, location: u16, sequence: u32) -> bool {
        crate::types::Player::from_id(player).is_some_and(|p| {
            self.field
                .is_location_useable_wide(p, u32::from(location), sequence)
        })
    }

    pub(crate) fn random_select(
        &mut self,
        player: u8,
        cards: &[CardId],
        count: usize,
    ) -> Vec<CardId> {
        use crate::types::constants as c;
        let count = count.min(cards.len());
        if count == 0 {
            return Vec::new();
        }
        let mut picked: Vec<CardId> = if count == cards.len() {
            cards.to_vec()
        } else {
            let mut set = std::collections::BTreeSet::new();
            while set.len() < count {
                let i = self
                    .rng
                    .next_in_range(0, i32::try_from(cards.len() - 1).expect("small"));
                set.insert(cards[usize::try_from(i).expect("in range")]);
            }
            set.into_iter().collect()
        };
        picked.sort_unstable();
        let infos: Vec<_> = picked
            .iter()
            .map(|id| self.cards[id.0 as usize].clone())
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_RANDOM_SELECTED as u8)
                .u8(player)
                .u32(infos.len() as u32);
            for k in &infos {
                k.write_info_location(w);
            }
        });
        picked
    }

    pub(crate) fn set_shuffle_check_disabled(&mut self, disabled: bool) {
        self.core.adjust.shuffle_check_disabled = disabled;
    }

    pub(crate) fn hint_selection(&mut self, cards: &[CardId], selection: bool) {
        use crate::types::constants as c;
        let infos: Vec<_> = cards
            .iter()
            .map(|id| self.cards[id.0 as usize].clone())
            .collect();
        emit!(self, |w| {
            w.u8(if selection {
                c::MSG_CARD_SELECTED
            } else {
                c::MSG_BECOME_TARGET
            } as u8)
                .u32(infos.len() as u32);
            for k in &infos {
                k.write_info_location(w);
            }
        });
    }

    pub(crate) fn confirm_decktop(&mut self, player: u8, count: u32) -> Vec<CardId> {
        use crate::types::constants as c;
        let main = &self.field.players[usize::from(player)].main;
        let count = (count as usize).min(main.len());
        if self.core.adjust.deck_reversed && main.len() > count {
            let ptop = main[main.len() - 1 - count];
            self.emit_deck_top(player, count as u32, ptop);
        }
        let main = &self.field.players[usize::from(player)].main;
        let top: Vec<CardId> = main.iter().rev().take(count).copied().collect();
        let infos: Vec<_> = top
            .iter()
            .map(|id| self.cards[id.0 as usize].clone())
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_CONFIRM_DECKTOP as u8)
                .u8(player)
                .u32(infos.len() as u32);
            for k in &infos {
                w.u32(k.data.code)
                    .u8(k.controller.map_or(2, crate::types::Player::id))
                    .u8(k.location)
                    .u32(k.sequence);
            }
        });
        let mut revealed = top;
        revealed.sort_unstable();
        revealed
    }

    pub(crate) fn confirm_extratop(&mut self, player: u8, count: u32) {
        use crate::types::constants as c;
        let pf = &self.field.players[usize::from(player)];
        let skip = pf.extra_p_count as usize;
        let avail = pf.extra.len().saturating_sub(skip);
        let count = (count as usize).min(avail);
        let top: Vec<CardId> = pf
            .extra
            .iter()
            .rev()
            .skip(skip)
            .take(count)
            .copied()
            .collect();
        let infos: Vec<_> = top
            .iter()
            .map(|id| self.cards[id.0 as usize].clone())
            .collect();
        emit!(self, |w| {
            w.u8(c::MSG_CONFIRM_EXTRATOP as u8)
                .u8(player)
                .u32(infos.len() as u32);
            for k in &infos {
                w.u32(k.data.code)
                    .u8(k.controller.map_or(2, crate::types::Player::id))
                    .u8(k.location)
                    .u32(k.sequence);
            }
        });
    }

    pub(crate) fn set_selfdes_disabled(&mut self, disabled: bool) {
        self.core.adjust.selfdes_disabled = disabled;
    }

    pub(crate) fn discard_deck(&mut self, player: u8, count: u16, reason: u32) {
        let player = crate::types::Player::from_id(player).expect("a deck owner is 0 or 1");
        self.proc.emplace(crate::processor::Unit::DiscardDeck {
            player,
            count,
            reason,
        });
    }

    pub(crate) fn shuffle(&mut self, player: u8, location: u8) {
        let p = crate::types::Player::from_id(player).expect("a player is 0 or 1");
        match u64::from(location) {
            crate::types::constants::LOCATION_HAND => self.shuffle_hand(p),
            crate::types::constants::LOCATION_DECK => self.shuffle_deck(p),
            _ => self.shuffle_extra(p),
        }
    }

    pub(crate) fn start_return_to_field(
        &mut self,
        card: CardId,
        position: Option<u8>,
        zone: u32,
    ) -> bool {
        use crate::types::constants as c;
        let k = &self.cards[card.0 as usize];
        if k.reason & c::REASON_TEMPORARY as u32 == 0 {
            return false;
        }
        let pos = u32::from(position.unwrap_or(k.previous.position as u8));
        let (Some(player), location) = (k.previous.controller, k.previous.location) else {
            return false;
        };
        self.card_enable_field_effect(card, false);
        self.adjust_instant();
        self.refresh_location_info_instant();
        self.return_to_field(card, player, location, pos, zone);
        true
    }

    /// Upstream: `card::is_can_be_material`, `card::is_can_be_fusion_material`, `card::is_can_be_synchro_material`, `card::is_can_be_ritual_material`, `card::is_can_be_xyz_material`, `card::is_can_be_link_material` The `kind` selects the overload.
    pub(crate) fn card_can_be_material(
        &mut self,
        card: CardId,
        kind: u8,
        scard: Option<CardId>,
        player: u8,
        summon_type: u64,
        reason: u32,
    ) -> Option<bool> {
        use crate::types::constants as c;
        const FUSION: u64 = 0x4300_0000;
        const SYNCHRO: u64 = 0x4600_0000;
        const RITUAL: u64 = 0x4500_0000;
        const XYZ: u64 = 0x4900_0000;
        const LINK: u64 = 0x4c00_0000;
        // kind: 0 generic (dispatch on `summon_type`), 1 fusion, 2 synchro, 3 ritual, 4 xyz, 5 link
        let kind = if kind != 0 {
            kind
        } else if summon_type & FUSION != 0 {
            1
        } else if summon_type & SYNCHRO != 0 {
            2
        } else if summon_type & RITUAL != 0 {
            3
        } else if summon_type & XYZ != 0 {
            4
        } else if summon_type & LINK != 0 {
            5
        } else {
            0
        };
        if Some(card) == scard {
            return Some(false);
        }
        let forbidden = self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0;
        let t = u64::from(self.cards[card.0 as usize].data.card_type);
        let is_monster_now = |d: &mut Self| u64::from(d.card_get_type(card)) & c::TYPE_MONSTER != 0;
        // `get_type(scard, sumtype, playerid)` of the synchro, Xyz and Link checks
        let is_monster_for = |d: &mut Self, sumtype: u64| {
            u64::from(d.card_get_type_ctx(
                card,
                crate::card_props::SummonCtx {
                    scard,
                    sumtype,
                    player,
                },
            )) & c::TYPE_MONSTER
                != 0
        };
        let player_arg = i64::from(player);
        // `peffect->get_value(scard, n)` over every effect of `code`: whether any value is non-zero
        let any_value = |d: &mut Self, code: u64, extra: &[i64]| -> bool {
            for e in d.card_filter_effect(card, code as u32, false) {
                if d.effect_get_value(e, scard, extra) != 0 {
                    return true;
                }
            }
            false
        };
        Some(match kind {
            1 => {
                if forbidden
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_FUSION_MATERIAL,
                        &[summon_type as i64],
                    )
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_MATERIAL,
                        &[summon_type as i64, player_arg],
                    )
                {
                    return Some(false);
                }
                if scard.is_some() {
                    let extra = self.card_filter_effect(
                        card,
                        c::EFFECT_EXTRA_FUSION_MATERIAL as u32,
                        false,
                    );
                    if !extra.is_empty() {
                        return Some(
                            extra
                                .into_iter()
                                .any(|e| self.effect_get_value(e, scard, &[]) != 0),
                        );
                    }
                    true
                } else {
                    let on_field =
                        u64::from(self.cards[card.0 as usize].location) & c::LOCATION_ONFIELD != 0;
                    !(!on_field
                        && t & c::TYPE_MONSTER == 0
                        && self
                            .card_is_affected_by_effect(
                                card,
                                c::EFFECT_EXTRA_FUSION_MATERIAL as u32,
                            )
                            .is_none())
                }
            }
            2 => {
                if t & c::TYPE_XYZ != 0
                    && self
                        .card_is_affected_by_effect(card, c::EFFECT_RANK_LEVEL as u32)
                        .is_none()
                    && self
                        .card_is_affected_by_effect(card, c::EFFECT_RANK_LEVEL_S as u32)
                        .is_none()
                {
                    return Some(false);
                }
                if t & c::TYPE_LINK != 0
                    && self
                        .card_is_affected_by_effect(card, c::EFFECT_SYNCHRO_LEVEL as u32)
                        .is_none()
                {
                    return Some(false);
                }
                if !is_monster_for(self, SYNCHRO) {
                    return Some(false);
                }
                if let Some(s) = scard {
                    let (k, sk) = (&self.cards[card.0 as usize], &self.cards[s.0 as usize]);
                    if u64::from(k.location) == c::LOCATION_MZONE
                        && k.controller != sk.controller
                        && self
                            .card_is_affected_by_effect(card, c::EFFECT_SYNCHRO_MATERIAL as u32)
                            .is_none()
                    {
                        return Some(false);
                    }
                }
                !(forbidden
                    || any_value(self, c::EFFECT_CANNOT_BE_SYNCHRO_MATERIAL, &[])
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_MATERIAL,
                        &[SYNCHRO as i64, player_arg],
                    ))
            }
            3 => {
                if !is_monster_now(self)
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_MATERIAL,
                        &[RITUAL as i64, player_arg],
                    )
                {
                    return Some(false);
                }
                if self.cards[card.0 as usize].location == crate::field::GRAVE {
                    return Some(
                        self.card_filter_effect(
                            card,
                            c::EFFECT_EXTRA_RITUAL_MATERIAL as u32,
                            false,
                        )
                        .into_iter()
                        .any(|e| self.effect_get_value(e, scard, &[]) != 0),
                    );
                }
                true
            }
            4 => {
                if t & c::TYPE_TOKEN != 0 {
                    return Some(false);
                }
                let on_field =
                    u64::from(self.cards[card.0 as usize].location) & c::LOCATION_ONFIELD != 0;
                if (!on_field || reason as u64 & c::REASON_MATERIAL != 0) && forbidden {
                    return Some(false);
                }
                if reason as u64 & c::REASON_EFFECT != 0 {
                    let controller = self.cards[card.0 as usize]
                        .controller
                        .map_or(crate::chain::PLAYER_NONE, |p| p.id());
                    return Some(controller == player || self.card_is_capable_change_control(card));
                }
                if !is_monster_for(self, XYZ) {
                    return Some(false);
                }
                !(reason as u64 & c::REASON_MATERIAL != 0
                    && (any_value(self, c::EFFECT_CANNOT_BE_XYZ_MATERIAL, &[])
                        || any_value(
                            self,
                            c::EFFECT_CANNOT_BE_MATERIAL,
                            &[XYZ as i64, player_arg],
                        )))
            }
            5 => {
                !(!is_monster_for(self, LINK)
                    || forbidden
                    || any_value(self, c::EFFECT_CANNOT_BE_LINK_MATERIAL, &[])
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_MATERIAL,
                        &[LINK as i64, player_arg],
                    ))
            }
            _ => {
                !(forbidden
                    || any_value(
                        self,
                        c::EFFECT_CANNOT_BE_MATERIAL,
                        &[summon_type as i64, player_arg],
                    ))
            }
        })
    }

    pub(crate) fn script_change_attack_target(
        &mut self,
        target: Option<CardId>,
        ignore: bool,
    ) -> bool {
        Duel::change_attack_target(self, target, ignore)
    }

    pub(crate) fn script_change_attacker(&mut self, new_attacker: CardId, ignore_count: bool) {
        Duel::change_attacker(self, new_attacker, ignore_count);
    }

    pub(crate) fn script_start_chain_attack(&mut self, target: Option<CardId>, set_target: bool) {
        Duel::start_chain_attack(self, target, set_target);
    }

    pub(crate) fn script_card_can_chain_attack(
        &mut self,
        card: CardId,
        ac: u8,
        monsters_only: bool,
    ) -> bool {
        Duel::card_can_chain_attack(self, card, ac, monsters_only)
    }

    pub(crate) fn set_spsummon_code(&mut self, card: CardId, code: u32) {
        self.cards[card.0 as usize].spsummon_code = code;
    }

    pub(crate) fn set_card_setcodes(&mut self, card: CardId, mut setcodes: Vec<u16>) {
        setcodes.sort_unstable();
        setcodes.dedup();
        self.cards[card.0 as usize].data.setcodes = setcodes;
    }

    pub(crate) fn set_card_cover(&mut self, card: CardId, cover: u32) {
        self.cards[card.0 as usize].cover = cover;
    }

    pub(crate) fn card_attackable_targets(&mut self, card: CardId) -> (Vec<CardId>, bool) {
        let chain_attack =
            self.core.battle.chain_attacker_id == self.cards[card.0 as usize].fieldid;
        let (_, targets) = self.get_attack_target(card, chain_attack, true);
        (targets, self.cards[card.0 as usize].direct_attackable)
    }

    pub(crate) fn assume_property(&mut self, card: CardId, kind: u32, value: u64) {
        self.cards[card.0 as usize].assume.insert(kind, value);
        self.core.adjust.assumes.insert(card);
    }

    /// Upstream: `duel::restore_assumes`.
    pub(crate) fn assume_reset(&mut self) {
        for id in std::mem::take(&mut self.core.adjust.assumes) {
            self.cards[id.0 as usize].assume.clear();
        }
    }

    pub(crate) fn debug_set_player_info(
        &mut self,
        player: u8,
        lp: u32,
        start_count: u32,
        draw_count: u32,
    ) {
        let cfg = &mut self.players[usize::from(player)];
        cfg.life_points = lp;
        cfg.starting_draw = start_count;
        cfg.draw_per_turn = draw_count;
        self.field.players[usize::from(player)].lp = i32::try_from(lp).unwrap_or(i32::MAX);
        self.field.players[usize::from(player)].start_lp = i32::try_from(lp).unwrap_or(i32::MAX);
    }

    pub(crate) fn debug_add_card(
        &mut self,
        code: u32,
        owner: u8,
        player: u8,
        location: u16,
        sequence: u16,
        position: u8,
        proc: bool,
    ) -> Result<Option<CardId>, String> {
        let mut position = position;
        let Some(owner_p) = Player::from_id(owner) else {
            return Ok(None);
        };
        let Some(controller) = Player::from_id(player) else {
            return Ok(None);
        };
        let sequence = u32::from(sequence);
        if !self
            .field
            .is_field_location_valid(u32::from(location), sequence)
            || sequence > 31
        {
            return Err("Passed invalid location".to_owned());
        }
        // the zone a named one (`LOCATION_EMZONE`...) stands for
        let columns = u32::from(self.field.is_flag(c::DUEL_3_COLUMNS_FIELD));
        let (loc, slot, pzone) = match u64::from(location) {
            c::LOCATION_PZONE => {
                let slot = self.field.pzone_index(sequence) as u32;
                (field::SZONE, slot, true)
            }
            c::LOCATION_FZONE => (field::SZONE, 5, false),
            c::LOCATION_STZONE => (field::SZONE, sequence + columns, false),
            c::LOCATION_MMZONE => (field::MZONE, sequence + columns, false),
            c::LOCATION_EMZONE => (field::MZONE, sequence + 5, false),
            _ => {
                let loc = u8::try_from(location)
                    .ok()
                    .filter(|loc| {
                        [
                            field::DECK,
                            field::HAND,
                            field::EXTRA,
                            field::GRAVE,
                            field::REMOVED,
                            field::MZONE,
                            field::SZONE,
                        ]
                        .contains(loc)
                    })
                    .ok_or("Passed invalid location")?;
                (loc, sequence, false)
            }
        };
        // the card of an occupied zone, which gets the new one as a material; upstream does this for the plain zones only
        let mut holder = None;
        if !self
            .field
            .is_location_useable_wide(controller, u32::from(location), sequence)
        {
            if u64::from(location) & c::LOCATION_ONFIELD == 0 {
                return Ok(None);
            }
            holder = self.field_card_at(player, location, sequence);
            if holder.is_none() {
                // a disabled zone, or an Extra Monster Zone the opponent uses
                return Ok(None);
            }
        }
        let mut data = self.host.card_data(code).unwrap_or_default();
        // `duel::new_card` stamps the code even when the reader knows no such card
        data.code = code;
        let script = crate::card::script_code(&data);
        let is_pendulum = u64::from(data.card_type) & c::TYPE_PENDULUM != 0;
        if loc == field::EXTRA && (position == 0 || !is_pendulum) {
            position = c::POS_FACEDOWN_DEFENSE as u8;
        }
        let id = CardId(u32::try_from(self.cards.len()).expect("card count fits u32"));
        let mut card = Card::new(data, owner_p);
        card.lua =
            self.with_state(|l| l.register_object(crate::script::lua::ObjKind::Card, id.0, false));
        self.cards.push(card);
        if code != 0 {
            self.run_card_script(id, script);
        }
        if let Some(holder) = holder {
            self.card_xyz_add(holder, id);
            if proc {
                self.cards[id.0 as usize].status |= c::STATUS_PROC_COMPLETE as u32;
            }
            return Ok(Some(id));
        }
        // read by `add_card`: a face-up Pendulum Monster stays in the Extra Deck
        self.cards[id.0 as usize].sendto.position = u32::from(position);
        let placed = self.place_card_z(controller, id, loc, slot, pzone);
        self.cards[id.0 as usize].position = u32::from(position);
        if placed {
            let faceup = u32::from(position) & (c::POS_FACEUP as u32) != 0;
            if loc & field::ONFIELD == 0 || faceup {
                self.card_enable_field_effect(id, true);
                self.adjust_instant();
            }
            if proc {
                self.cards[id.0 as usize].status |= c::STATUS_PROC_COMPLETE as u32;
            }
        }
        Ok(Some(id))
    }

    pub(crate) fn debug_pre_equip(&mut self, equip_card: CardId, target: CardId) -> bool {
        let (el, tl, tp) = (
            self.cards[equip_card.0 as usize].location,
            self.cards[target.0 as usize].location,
            self.cards[target.0 as usize].position,
        );
        if el != field::SZONE || tl != field::MZONE || tp & (c::POS_FACEDOWN as u32) != 0 {
            return false;
        }
        self.card_equip(equip_card, target, false);
        let t = &mut self.cards[equip_card.0 as usize].target_cards;
        if let Err(at) = t.binary_search(&target) {
            t.insert(at, target);
        }
        let o = &mut self.cards[target.0 as usize].target_owner;
        if let Err(at) = o.binary_search(&equip_card) {
            o.insert(at, equip_card);
        }
        true
    }

    pub(crate) fn debug_pre_set_target(&mut self, card: CardId, target: CardId) {
        self.card_add_card_target(card, target);
    }

    pub(crate) fn activate_effect(&mut self, effect: crate::ids::EffectId) {
        self.proc
            .emplace(crate::processor::Unit::ActivateEffect { effect });
    }

    pub(crate) fn copy_effect(
        &mut self,
        card: CardId,
        code: u32,
        reset: u32,
        count: u8,
    ) -> Result<i32, String> {
        use crate::types::constants as c;
        let data = self.host.card_data(code).unwrap_or_default();
        if u64::from(data.card_type) & c::TYPE_NORMAL != 0 {
            return Ok(-1);
        }
        let copying = c::STATUS_COPYING_EFFECT as u32;
        self.cards[card.0 as usize].status |= copying;
        let (cr, crc) = (
            self.core.counts.copy_reset,
            self.core.counts.copy_reset_count,
        );
        self.core.counts.copy_reset = reset;
        self.core.counts.copy_reset_count = u16::from(count);
        let handle = self.cards[card.0 as usize].lua.clone();
        self.ensure_card_class(code);
        let mut errors = Vec::new();
        self.with_lua(|lua| {
            lua.call_code_function(
                code,
                "initial_effect",
                &[crate::script::lua::Param::Object(&handle)],
                &mut |m| errors.push(m.to_owned()),
            )
        });
        for e in errors {
            self.host.log(LogKind::Error, &e);
        }
        self.infos.copy_id += 1;
        self.cards[card.0 as usize].status &= !copying;
        self.core.counts.copy_reset = cr;
        self.core.counts.copy_reset_count = crc;
        let card_type = u64::from(self.cards[card.0 as usize].data.card_type);
        if card_type & c::TYPE_MONSTER != 0 && card_type & c::TYPE_EFFECT == 0 {
            let owner = self
                .core
                .reason_effect
                .and_then(|r| self.effect_get_handler(r))
                .unwrap_or(card);
            let mut e = crate::script::effect::EffectData::new(Some(owner), 0);
            e.kind = c::EFFECT_TYPE_SINGLE as u16;
            e.code = c::EFFECT_ADD_TYPE as u32;
            e.value = c::TYPE_EFFECT as i32;
            e.flag[0] = 0x0400; // EFFECT_FLAG_CANNOT_DISABLE
            e.reset_flag = reset;
            e.reset_count = u16::from(count);
            let id = crate::ids::EffectId(
                u32::try_from(self.effects.len()).expect("effect count fits u32"),
            );
            e.lua = self.with_state(|l| {
                l.register_object(crate::script::lua::ObjKind::Effect, id.0, false)
            });
            self.effects.push(e);
            self.card_add_effect(card, id)?;
        }
        Ok(i32::from(self.infos.copy_id) - 1)
    }

    /// Upstream: `card::replace_effect`.
    pub(crate) fn replace_effect(
        &mut self,
        card: CardId,
        code: u32,
        reset: u32,
        count: u8,
        recreating: bool,
    ) -> Result<i32, String> {
        use crate::types::constants as c;
        let data = self.host.card_data(code).unwrap_or_default();
        if u64::from(data.card_type) & c::TYPE_NORMAL != 0 {
            return Ok(-1);
        }
        let status_of = |d: &Self| d.cards[card.0 as usize].status;
        if status_of(self) & c::STATUS_EFFECT_REPLACED as u32 != 0 {
            self.cards[card.0 as usize].status &= !(c::STATUS_EFFECT_REPLACED as u32);
        }
        let fx = &self.cards[card.0 as usize].effects;
        let mut all: Vec<crate::ids::EffectId> =
            [&fx.single, &fx.equip, &fx.target, &fx.xmaterial, &fx.field]
                .iter()
                .flat_map(|k| k.0.iter().map(|&(_, e)| e))
                .collect();
        all.sort_by_key(|e| e.0);
        for e in all {
            if self.effects[e.0 as usize].flag[0] & (0x0001 | 0x2000) != 0 {
                self.card_remove_effect(card, e)?;
            }
        }
        let (cr, crc) = (
            self.core.counts.copy_reset,
            self.core.counts.copy_reset_count,
        );
        self.core.counts.copy_reset = reset;
        self.core.counts.copy_reset_count = u16::from(count);
        let initializing = c::STATUS_INITIALIZING as u32;
        let copying = c::STATUS_COPYING_EFFECT as u32;
        self.cards[card.0 as usize].status |= initializing;
        if !recreating {
            self.cards[card.0 as usize].status |= copying;
        }
        let handle = self.cards[card.0 as usize].lua.clone();
        self.ensure_card_class(code);
        let mut errors = Vec::new();
        self.with_lua(|lua| {
            lua.call_code_function(
                code,
                "initial_effect",
                &[crate::script::lua::Param::Object(&handle)],
                &mut |m| errors.push(m.to_owned()),
            )
        });
        for e in errors {
            self.host.log(LogKind::Error, &e);
        }
        self.cards[card.0 as usize].status &= !(initializing | copying);
        self.core.counts.copy_reset = cr;
        self.core.counts.copy_reset_count = crc;
        self.infos.copy_id += 1;
        self.cards[card.0 as usize].status |= c::STATUS_EFFECT_REPLACED as u32;
        let card_type = u64::from(self.cards[card.0 as usize].data.card_type);
        if card_type & c::TYPE_MONSTER != 0 && card_type & c::TYPE_EFFECT == 0 {
            let owner = self
                .core
                .reason_effect
                .and_then(|r| self.effect_get_handler(r))
                .unwrap_or(card);
            let mut e = crate::script::effect::EffectData::new(Some(owner), 0);
            e.kind = c::EFFECT_TYPE_SINGLE as u16;
            e.code = c::EFFECT_ADD_TYPE as u32;
            e.value = c::TYPE_EFFECT as i32;
            e.flag[0] = 0x0400;
            e.reset_flag = reset;
            e.reset_count = u16::from(count);
            let id = crate::ids::EffectId(
                u32::try_from(self.effects.len()).expect("effect count fits u32"),
            );
            e.lua = self.with_state(|l| {
                l.register_object(crate::script::lua::ObjKind::Effect, id.0, false)
            });
            self.effects.push(e);
            self.card_add_effect(card, id)?;
        }
        Ok(i32::from(self.infos.copy_id) - 1)
    }

    /// Upstream: `for(auto& peffect : pduel->uncopy) pduel->delete_effect(peffect); pduel->uncopy.clear();`: the Lua
    /// handles of the effects `CopyEffect` / `ReplaceEffect` refused to register (the caller marks them deleted).
    pub(crate) fn take_uncopied_effect_handles(&mut self) -> Vec<crate::script::lua::ObjHandle> {
        std::mem::take(&mut self.core.counts.uncopy)
            .into_iter()
            .map(|e| std::mem::take(&mut self.effects[e.0 as usize].lua))
            .collect()
    }

    /// Upstream: `card::recreate`.
    pub(crate) fn recreate_card_data(&mut self, card: CardId, code: u32) -> bool {
        if code == 0 {
            return false;
        }
        self.cards[card.0 as usize].data = self.host.card_data(code).unwrap_or_default();
        self.effects.touch(); // the gate reads the handler's card type
        true
    }

    pub(crate) fn set_card_code(&mut self, card: CardId, code: u32) {
        self.cards[card.0 as usize].data.code = code;
    }

    pub(crate) fn overwrite_card_data(
        &mut self,
        card: CardId,
        patch: crate::script::lua::CardDataPatch,
    ) {
        self.effects.touch(); // the gate reads the handler's card type
        let d = &mut self.cards[card.0 as usize].data;
        if let Some(v) = patch.alias {
            d.alias = v;
        }
        for s in patch.setcodes {
            if !d.setcodes.contains(&s) {
                d.setcodes.push(s);
            }
        }
        d.setcodes.sort_unstable();
        if let Some(v) = patch.card_type {
            d.card_type = v;
        }
        if let Some(v) = patch.level {
            d.level = v;
        }
        if let Some(v) = patch.attribute {
            d.attribute = v;
        }
        if let Some(v) = patch.race {
            d.race = v;
        }
        if let Some(v) = patch.attack {
            d.attack = v;
        }
        if let Some(v) = patch.defense {
            d.defense = v;
        }
        if let Some(v) = patch.left_scale {
            d.left_scale = v;
        }
        if let Some(v) = patch.right_scale {
            d.right_scale = v;
        }
        if let Some(v) = patch.link_marker {
            d.link_marker = v;
        }
    }

    pub(crate) fn check_activate_effect(
        &mut self,
        card: CardId,
        neglect_con: bool,
        neglect_cost: bool,
        copy_info: bool,
        apply_copy: bool,
    ) -> Option<(crate::ids::EffectId, crate::chain::TEvent)> {
        use crate::types::constants as c;
        let effects: Vec<crate::ids::EffectId> = self.cards[card.0 as usize]
            .effects
            .field
            .0
            .iter()
            .map(|&(_, e)| e)
            .filter(|e| u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_ACTIVATE != 0)
            .collect();
        let player = self.core.reason_player;
        for e in effects {
            if let Some(ev) = self.check_event_c(
                e,
                player,
                neglect_con,
                neglect_cost,
                copy_info && apply_copy,
            ) {
                return Some((e, ev));
            }
        }
        None
    }

    pub(crate) fn force_attack(&mut self, attacker: CardId, target: CardId) {
        self.core.battle.set_forced_attack = true;
        self.core.battle.forced_attacker = Some(attacker);
        self.core.battle.forced_attack_target = Some(target);
    }

    /// Upstream: `Debug.ReloadFieldBegin(flag, rule, build)`: `duel::clear()` (every card, effect and the field are
    /// dropped, a fresh field with the default options is built) and the duel options. Returns the Lua handles of the
    /// dropped cards and effects, which the caller marks deleted.
    pub(crate) fn debug_reload_field_begin(
        &mut self,
        flag: u64,
        rule: u8,
        build: bool,
    ) -> Vec<crate::script::lua::ObjHandle> {
        use crate::types::constants as c;
        let mut handles: Vec<crate::script::lua::ObjHandle> = Vec::new();
        handles.extend(self.cards.iter_mut().map(|k| std::mem::take(&mut k.lua)));
        handles.extend(self.effects.iter_mut().map(|e| std::mem::take(&mut e.lua)));
        self.cards.clear();
        self.effects.clear();
        self.gate_sig.clear();
        // groups that are still around lose their cards (`pgroup->container.clear()`)
        for g in self.groups.values_mut() {
            g.container.clear();
            g.iterator_dirty = true;
        }
        // `field(this, default_options)`: 8000 LP, draw 5 at the start, 1 per turn, no duel options
        let default = PlayerConfig {
            life_points: 8000,
            starting_draw: 5,
            draw_per_turn: 1,
        };
        self.players = [default; 2];
        self.field = Field {
            players: [
                PlayerField::new(default.life_points),
                PlayerField::new(default.life_points),
            ],
            options: 0,
            field_id: 1,
            turn_id: 0,
            effects: crate::effects::FieldEffects::default(),
        };
        self.proc = crate::processor::Processor::default();
        self.infos = crate::processor::Infos::default();
        self.core = crate::processor::Core::new();
        self.events = crate::chain::EventQueues::default();
        self.returns = Vec::new();
        self.return_cards = crate::processor::ReturnCards::default();
        self.overlay_holders = Vec::new();
        let mut flag = flag;
        if rule != 0 && !build {
            flag |= match rule {
                1 => c::DUEL_MODE_MR1,
                2 => c::DUEL_MODE_MR2,
                3 => c::DUEL_MODE_MR3,
                4 => c::DUEL_MODE_MR4,
                5 => c::DUEL_MODE_MR5,
                _ => 0,
            };
        }
        self.field.options = flag;
        handles
    }

    /// Upstream: `Debug.ReloadFieldEnd()` before its yield: the shuffle checks are cleared and `field::reload_field_info`
    /// queues `MSG_RELOAD_FIELD`.
    pub(crate) fn debug_reload_field_end(&mut self) {
        self.core.adjust.shuffle_hand_check = [false; 2];
        self.core.adjust.shuffle_deck_check = [false; 2];
        self.reload_field_info();
    }

    pub(crate) fn debug_pre_summon(
        &mut self,
        card: CardId,
        summon_type: u32,
        location: u8,
        sequence: u32,
        pzone: bool,
    ) {
        let k = &mut self.cards[card.0 as usize];
        k.summon_type = summon_type;
        k.summon_pzone = pzone;
        k.summon_location = location;
        k.summon_sequence = sequence;
    }

    pub(crate) fn debug_pre_add_counter(&mut self, card: CardId, countertype: u16, count: u16) {
        let need_enable: u16 = 0x2000;
        let cttype = countertype & !need_enable;
        let entry = self.cards[card.0 as usize]
            .counters
            .entry(cttype)
            .or_insert([0, 0]);
        if countertype & 0x1000 != 0 && countertype & need_enable == 0 {
            entry[0] += count;
        } else {
            entry[1] += count;
        }
    }

    pub(crate) fn debug_string_message(&mut self, message: u8, text: &[u8]) {
        let max = if u64::from(message) == crate::types::constants::MSG_AI_NAME {
            100
        } else {
            1024
        };
        let text = &text[..text.len().min(max)];
        emit!(self, |w| {
            w.u8(message)
                .u16(u16::try_from(text.len()).expect("at most 1024"))
                .bytes(text)
                .u8(0);
        });
    }

    pub(crate) fn negate_summon(&mut self, cards: Vec<CardId>) -> Result<(), String> {
        use crate::types::constants as c;
        let mut sumplayer = crate::chain::PLAYER_NONE;
        for &card in &cards {
            let k = &mut self.cards[card.0 as usize];
            sumplayer = k
                .summon_player
                .map_or(crate::chain::PLAYER_NONE, |p| p.id());
            k.status &= !(c::STATUS_SUMMONING as u32);
            k.status |= c::STATUS_SUMMON_DISABLED as u32;
            const SUMMON_TYPE_PENDULUM: u32 = 0x4a00_0000;
            if k.summon_type & SUMMON_TYPE_PENDULUM != SUMMON_TYPE_PENDULUM {
                k.status &= !(c::STATUS_PROC_COMPLETE as u32);
            }
        }
        let code = if self.check_event(c::EVENT_SUMMON as u32).is_some() {
            c::EVENT_SUMMON_NEGATED
        } else if self.check_event(c::EVENT_FLIP_SUMMON as u32).is_some() {
            c::EVENT_FLIP_SUMMON_NEGATED
        } else if self.check_event(c::EVENT_SPSUMMON as u32).is_some() {
            c::EVENT_SPSUMMON_NEGATED
        } else {
            0
        };
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        self.raise_event_cards(
            Some(cards),
            code as u32,
            re,
            c::REASON_EFFECT as u32,
            rp,
            sumplayer,
            0,
        );
        self.process_instant_event();
        Ok(())
    }

    pub(crate) fn script_swap_control(
        &mut self,
        cards1: Vec<CardId>,
        cards2: Vec<CardId>,
        reset_phase: u16,
        reset_count: u8,
    ) {
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        Duel::swap_control(self, re, rp, cards1, cards2, reset_phase, reset_count);
    }

    pub(crate) fn script_get_control(
        &mut self,
        cards: Vec<CardId>,
        player: u8,
        reset_phase: u16,
        reset_count: u8,
        zone: u32,
        chose_player: Option<u8>,
    ) {
        let chose = chose_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        Duel::get_control(
            self,
            cards,
            effect,
            chose,
            player,
            reset_phase,
            reset_count,
            zone,
        );
    }

    pub(crate) fn release_cards(
        &mut self,
        cards: Vec<CardId>,
        reason: u32,
        reason_player: Option<u8>,
    ) {
        let rp = reason_player.unwrap_or(self.core.reason_player);
        let effect = self.core.reason_effect;
        self.release(cards, effect, reason, crate::types::Player::from_id(rp));
    }

    pub(crate) fn chain_solving(&self) -> bool {
        self.core.chains.chain_solving
    }

    pub(crate) fn phase_action(&self) -> bool {
        self.core.phase_action
    }

    /// Upstream: `card::is_can_be_disabled_by_effect`.
    pub(crate) fn card_can_be_disabled_by_effect(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
        is_monster_effect: bool,
    ) -> Option<bool> {
        use crate::types::constants as c;
        let disabled = self.cards[card.0 as usize].status as u64 & c::STATUS_DISABLED != 0;
        if is_monster_effect && disabled {
            return Some(false);
        }
        if !is_monster_effect
            && disabled
            && u64::from(self.card_get_type(card)) & c::TYPE_TRAPMONSTER == 0
        {
            return Some(false);
        }
        if self
            .card_is_affected_by_effect(card, c::EFFECT_CANNOT_DISABLE as u32)
            .is_some()
        {
            return Some(false);
        }
        Some(self.card_is_affected_by(card, Some(effect)))
    }

    /// Upstream: `card::is_capable_be_battle_target(attacker)`.
    pub(crate) fn card_can_be_battle_target(&mut self, card: CardId, attacker: CardId) -> bool {
        use crate::types::constants as c;
        self.card_is_affected_by_effect_for(
            card,
            c::EFFECT_CANNOT_BE_BATTLE_TARGET as u32,
            attacker,
        )
        .is_none()
            && self
                .card_is_affected_by_effect_for(
                    attacker,
                    c::EFFECT_CANNOT_SELECT_BATTLE_TARGET as u32,
                    card,
                )
                .is_none()
            && self
                .card_is_affected_by_effect_for(
                    card,
                    c::EFFECT_IGNORE_BATTLE_TARGET as u32,
                    attacker,
                )
                .is_none()
    }

    pub(crate) fn card_leave_field_dest(&mut self, card: CardId) -> Option<u32> {
        use crate::types::constants as c;
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_TOKEN != 0 {
            return Some(0);
        }
        Some(self.card_leave_field_redirect(card, c::REASON_EFFECT as u32) as u32)
    }

    pub(crate) fn card_immune_to_effect(
        &mut self,
        card: CardId,
        effect: crate::ids::EffectId,
    ) -> Option<bool> {
        Some(!self.card_is_affected_by(card, Some(effect)))
    }

    /// `card::is_setable_szone(player, ignore_fd)`.
    pub(crate) fn card_setable_szone(
        &mut self,
        card: CardId,
        player: u8,
        ignore_fd: bool,
    ) -> Option<bool> {
        use crate::types::constants as c;
        let i = card.0 as usize;
        let t = u64::from(self.cards[i].data.card_type);
        if t & c::TYPE_FIELD == 0 && !ignore_fd {
            let controller = self.cards[i]
                .controller
                .map_or(c::PLAYER_NONE as u8, crate::types::Player::id);
            if self
                .useable_count_other(
                    Some(card),
                    player,
                    c::LOCATION_SZONE as u8,
                    controller,
                    crate::zones::LOCATION_REASON_TOFIELD,
                    0xff,
                )
                .0
                <= 0
            {
                return Some(false);
            }
        }
        if t & c::TYPE_MONSTER != 0
            && self
                .card_is_affected_by_effect(card, c::EFFECT_MONSTER_SSET as u32)
                .is_none()
        {
            return Some(false);
        }
        if u64::from(self.cards[i].status) & c::STATUS_FORBIDDEN != 0 {
            return Some(false);
        }
        if self.sset_blocked(card, player) {
            return Some(false);
        }
        Some(self.check_cost_condition(card, c::EFFECT_SSET_COST as u32, player))
    }

    pub(crate) fn script_spell_set_group(
        &mut self,
        setplayer: u8,
        toplayer: u8,
        cards: Vec<CardId>,
        confirm: bool,
    ) {
        let (Some(sp), Some(tp)) = (
            crate::types::Player::from_id(setplayer),
            crate::types::Player::from_id(toplayer),
        ) else {
            return;
        };
        let effect = self.core.reason_effect;
        self.proc.emplace(crate::processor::Unit::SpellSetGroup {
            setplayer: sp,
            toplayer: tp,
            targets: cards,
            confirm,
            reason_effect: effect,
            set_cards: Vec::new(),
            pre_set: Vec::new(),
            done: Vec::new(),
            used_zones: 0,
            seqs: Vec::new(),
        });
    }

    /// `duel::new_card(code)` as `Duel.CreateToken` uses it: no script, owned and controlled by
    /// `player`, in no location.
    pub(crate) fn create_token_card(&mut self, player: u8, code: u32) -> CardId {
        let owner = crate::types::Player::from_id(player).expect("a token player is 0 or 1");
        let mut data = if code != 0 {
            self.host.card_data(code).unwrap_or_default()
        } else {
            CardData::default()
        };
        data.code = code;
        let id = CardId(u32::try_from(self.cards.len()).expect("card count fits u32"));
        let script = crate::card::script_code(&data);
        let mut card = Card::new(data, owner);
        card.controller = Some(owner);
        card.lua =
            self.with_state(|l| l.register_object(crate::script::lua::ObjKind::Card, id.0, false));
        self.cards.push(card);
        // `interpreter::register_card` also runs the script's `initial_effect`
        if code != 0 {
            self.run_card_script(id, script);
        }
        id
    }

    /// `field::is_player_can_spsummon_monster`: the checks of `is_player_can_spsummon` against a
    /// monster described by `data` (upstream's `temp_card`).
    pub(crate) fn player_can_spsummon_monster(
        &mut self,
        player: u8,
        toplayer: u8,
        pos: u8,
        sumtype: u32,
        data: CardData,
    ) -> bool {
        let temp = match self.core.adjust.temp_card {
            Some(t) => t,
            None => {
                let id = CardId(u32::try_from(self.cards.len()).expect("card count fits u32"));
                let mut card = Card::new(CardData::default(), crate::types::Player::One);
                card.lua = self.with_state(|l| {
                    l.register_object(crate::script::lua::ObjKind::Card, id.0, false)
                });
                self.cards.push(card);
                self.core.adjust.temp_card = Some(id);
                id
            }
        };
        self.cards[temp.0 as usize].data = data;
        let effect = self.core.reason_effect;
        let r =
            self.is_player_can_spsummon(effect, sumtype, u32::from(pos), player, toplayer, temp);
        self.cards[temp.0 as usize].data = CardData::default();
        r
    }

    /// Upstream: `duel::read_card` The host callback; the data of a code is asked for every time (no cache).
    pub(crate) fn card_data_of_code(&mut self, code: u32) -> CardData {
        if code == 0 {
            CardData::default()
        } else {
            self.host.card_data(code).unwrap_or_default()
        }
    }

    pub(crate) fn card_summon_is_location(&self, card: CardId, loc: u16) -> bool {
        let k = &self.cards[card.0 as usize];
        let mut probe = Card::new(CardData::default(), crate::types::Player::One);
        probe.location = k.summon_location;
        probe.sequence = k.summon_sequence;
        probe.pzone = k.summon_pzone;
        probe.is_location(loc)
    }

    pub(crate) fn card_set_reason(&mut self, card: CardId, reason: u32, add: bool) {
        let k = &mut self.cards[card.0 as usize];
        if add {
            k.reason |= reason;
        } else {
            k.reason = reason;
        }
    }

    pub(crate) fn card_set_reason_card(&mut self, card: CardId, reason_card: CardId) {
        self.cards[card.0 as usize].reason_card = Some(reason_card);
    }

    pub(crate) fn card_set_reason_effect(&mut self, card: CardId, effect: crate::ids::EffectId) {
        self.cards[card.0 as usize].reason_effect = Some(effect);
    }

    pub(crate) fn card_set_reason_player(&mut self, card: CardId, player: u8) -> bool {
        // upstream accepts 0..=PLAYER_ALL
        if player > 3 {
            return false;
        }
        self.cards[card.0 as usize].reason_player = player;
        true
    }

    pub(crate) fn card_reason_card(&self, card: CardId) -> Option<CardId> {
        self.cards[card.0 as usize].reason_card
    }

    pub(crate) fn set_leave_confirmed(&mut self, card: CardId, cancel: bool) {
        let st = c::STATUS_LEAVE_CONFIRMED as u32;
        if cancel {
            self.cards[card.0 as usize].status &= !st;
        } else {
            if !self.core.chains.leave_confirmed.contains(&card) {
                self.core.chains.leave_confirmed.push(card);
            }
            self.cards[card.0 as usize].status |= st;
        }
    }

    pub(crate) fn effect_active_type(&mut self, effect: crate::ids::EffectId) -> u32 {
        self.effect_get_active_type(effect)
    }

    pub(crate) fn card_data_type(&self, card: CardId) -> u32 {
        self.cards[card.0 as usize].data.card_type
    }

    /// Upstream: `field::remove_counter` for a card (`Card.RemoveCounter`: `self = oppo = 0`).
    pub(crate) fn start_remove_counter(
        &mut self,
        card: CardId,
        rplayer: u8,
        kind: u16,
        count: u16,
        reason: u32,
    ) {
        self.proc.emplace(crate::processor::Unit::RemoveCounter {
            card: Some(card),
            rplayer,
            own: false,
            opponent: false,
            countertype: kind,
            count,
            reason,
        });
    }

    /// `Card:RemoveAllCounters`: the total removed.
    pub(crate) fn card_remove_all_counters(&mut self, card: CardId) -> u32 {
        use crate::types::constants as c;
        let all = std::mem::take(&mut self.cards[card.0 as usize].counters);
        let k = &self.cards[card.0 as usize];
        let (ctl, loc, seq) = (
            k.controller.map_or(2, crate::types::Player::id),
            k.location,
            k.sequence as u8,
        );
        let mut total = 0;
        for (&kind, n) in &all {
            let sum = n[0] + n[1];
            total += u32::from(sum);
            emit!(self, |w| {
                w.u8(c::MSG_REMOVE_COUNTER as u8)
                    .u16(kind)
                    .u8(ctl)
                    .u8(loc)
                    .u8(seq)
                    .u16(sum);
            });
        }
        total
    }

    /// `field::is_player_can_remove_counter` for a card.
    pub(crate) fn card_can_remove_counter(
        &mut self,
        player: u8,
        card: CardId,
        kind: u16,
        count: u16,
        reason: u32,
    ) -> bool {
        if self.card_counter(card, kind) >= u32::from(count) {
            return true;
        }
        self.rcounter_replace_check(player, kind, count, reason)
    }

    /// Upstream: `card::get_counter`.
    pub(crate) fn card_counter(&self, card: CardId, kind: u16) -> u32 {
        self.cards[card.0 as usize]
            .counters
            .get(&kind)
            .map_or(0, |n| u32::from(n[0]) + u32::from(n[1]))
    }

    pub(crate) fn card_all_counters(&self, card: CardId) -> Vec<(u16, u32)> {
        self.cards[card.0 as usize]
            .counters
            .iter()
            .map(|(&k, n)| (k, u32::from(n[0]) + u32::from(n[1])))
            .collect()
    }

    /// A single effect `code | value` (`EnableCounterPermit` / `SetCounterLimit`), owned and handled by `card`.
    pub(crate) fn add_counter_effect(
        &mut self,
        card: CardId,
        code: u64,
        value: i32,
        target: i32,
    ) -> crate::ids::EffectId {
        let mut e = crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
        e.kind = u16::try_from(crate::types::constants::EFFECT_TYPE_SINGLE).expect("fits");
        e.code = u32::try_from(code).expect("an effect code fits u32");
        e.value = value;
        e.target = target;
        self.effects.push(e);
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(card, id)
            .expect("a counter effect is always registrable");
        id
    }

    /// `card::is_can_add_counter`; `None` when a player `EFFECT_CANNOT_PLACE_COUNTER` effect exists.
    pub(crate) fn card_can_add_counter(
        &mut self,
        card: CardId,
        player: u8,
        countertype: u16,
        count: u16,
        singly: bool,
        loc: u32,
    ) -> Option<bool> {
        use crate::types::constants as c;
        const WITHOUT_PERMIT: u32 = 0x1000;
        const NEED_ENABLE: u32 = 0x2000;
        let i = card.0 as usize;
        let ct = u32::from(countertype);
        if count > 0 {
            if !self.player_can_place_counter_on(player, card, countertype, count) {
                return Some(false);
            }
            let k = &self.cards[i];
            if loc == 0
                && (u64::from(k.location) & c::LOCATION_ONFIELD == 0
                    || u64::from(k.position) & c::POS_FACEUP == 0)
            {
                return Some(false);
            }
            if ct & NEED_ENABLE != 0 && u64::from(k.status) & c::STATUS_DISABLED != 0 {
                return Some(false);
            }
        }
        let mut check = ct & WITHOUT_PERMIT != 0;
        if !check {
            for e in self.card_filter_effect(
                card,
                (c::EFFECT_COUNTER_PERMIT + u64::from(ct & 0xffff)) as u32,
                false,
            ) {
                let prange = self.effects[e.0 as usize].value as u32;
                if loc != 0 {
                    check = loc & prange != 0;
                } else if u64::from(self.cards[i].location) & c::LOCATION_ONFIELD != 0 {
                    let target = self.effects[e.0 as usize].target;
                    let filter = target == 0
                        || self.check_condition_args(
                            target,
                            &[
                                crate::effects::CArg::Effect(Some(e)),
                                crate::effects::CArg::Card(card),
                            ],
                        );
                    let k = &self.cards[i];
                    check = k.is_location(prange as u16)
                        && u64::from(k.position) & c::POS_FACEUP != 0
                        && filter;
                } else {
                    check = true;
                }
                if check {
                    break;
                }
            }
        }
        if !check {
            return Some(false);
        }
        let cttype = (ct & !NEED_ENABLE) as u16;
        let cur = self.card_counter(card, cttype);
        let limit = self
            .card_filter_effect(
                card,
                (c::EFFECT_COUNTER_LIMIT + u64::from(cttype)) as u32,
                false,
            )
            .iter()
            .map(|&e| u32::from(self.effects[e.0 as usize].value as u16))
            .min()
            .unwrap_or(0x1_0000);
        let count = if singly { 1 } else { u32::from(count) };
        Some(!(limit != 0x1_0000 && cur + count > limit))
    }

    /// `card::add_counter`; `None` when it needs an unported effect check.
    pub(crate) fn card_add_counter(
        &mut self,
        card: CardId,
        player: u8,
        countertype: u16,
        count: u16,
        singly: bool,
    ) -> Option<bool> {
        use crate::types::constants as c;
        const WITHOUT_PERMIT: u16 = 0x1000;
        const NEED_ENABLE: u16 = 0x2000;
        if !self.card_can_add_counter(card, player, countertype, count, singly, 0)? {
            return Some(false);
        }
        let cttype = countertype & !NEED_ENABLE;
        let mut pcount = u32::from(count);
        if singly {
            let limit = self
                .card_filter_effect(
                    card,
                    (c::EFFECT_COUNTER_LIMIT + u64::from(cttype)) as u32,
                    false,
                )
                .iter()
                .map(|&e| u32::from(self.effects[e.0 as usize].value as u16))
                .min()
                .unwrap_or(0x1_0000);
            if limit != 0x1_0000 {
                let mcount = limit.wrapping_sub(self.card_counter(card, cttype)) as u16;
                pcount = pcount.min(u32::from(mcount));
            }
        }
        let pcount = pcount as u16;
        let entry = self.cards[card.0 as usize]
            .counters
            .entry(cttype)
            .or_insert([0, 0]);
        if countertype & WITHOUT_PERMIT != 0 && countertype & NEED_ENABLE == 0 {
            entry[0] += pcount;
        } else {
            entry[1] += pcount;
        }
        let k = &self.cards[card.0 as usize];
        emit!(self, |w| {
            w.u8(c::MSG_ADD_COUNTER as u8)
                .u16(cttype)
                .u8(k.controller.map_or(2, crate::types::Player::id))
                .u8(k.location)
                .u8(k.sequence as u8)
                .u16(pcount);
        });
        let (effect, rp) = (self.core.reason_effect, self.core.reason_player);
        self.raise_single_event(
            card,
            None,
            (c::EVENT_ADD_COUNTER + u64::from(countertype)) as u32,
            effect,
            c::REASON_EFFECT as u32,
            rp,
            rp,
            u32::from(pcount),
        );
        self.process_single_event();
        let _ = player;
        Some(true)
    }

    pub(crate) fn card_relate_to_battle(&self, card: CardId) -> bool {
        let id = self.cards[card.0 as usize].fieldid_r;
        id == self.core.battle.pre_field[0] || id == self.core.battle.pre_field[1]
    }

    pub(crate) fn battle_flags(&self) -> (u8, bool, [u32; 2]) {
        (
            self.core.battle.attack_cost_paid,
            self.core.battle.damage_calculated,
            self.core.battle.battle_damage,
        )
    }

    pub(crate) fn set_attack_cost_paid(&mut self, paid: u8) {
        self.core.battle.attack_cost_paid = paid;
    }

    pub(crate) fn set_battle_damage(&mut self, player: u8, amount: u32) {
        self.core.battle.battle_damage[usize::from(player)] = amount;
    }

    pub(crate) fn set_unique_on_field(
        &mut self,
        card: CardId,
        pos: [u8; 2],
        code: u32,
        function: i32,
        location: u32,
    ) -> Result<(), String> {
        use crate::types::constants as c;
        {
            let k = &mut self.cards[card.0 as usize];
            k.unique_pos = pos;
            k.unique_code = code;
            k.unique_function = function;
            k.unique_location = location;
        }
        let mut e = crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
        e.kind = u16::try_from(c::EFFECT_TYPE_SINGLE).expect("fits");
        e.code = u32::try_from(c::EFFECT_UNIQUE_CHECK).expect("fits");
        e.flag[0] = 0x2000; // EFFECT_FLAG_COPY_INHERIT
        self.effects.push(e);
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(card, id)?;
        self.cards[card.0 as usize].unique_effect = Some(id);
        if u32::from(self.cards[card.0 as usize].location) & location != 0 {
            self.add_unique_card(card);
        }
        Ok(())
    }

    /// Upstream: `field::check_unique_onfield`, as a boolean (`true` when a uniqueness effect is violated).
    pub(crate) fn check_unique_onfield(
        &mut self,
        card: CardId,
        controller: u8,
        location: u32,
        ignore: Option<CardId>,
    ) -> bool {
        use crate::types::constants as c;
        let ucards: Vec<CardId> = self.core.adjust.unique_cards[usize::from(controller)]
            .iter()
            .copied()
            .collect();
        for u in ucards {
            let k = &self.cards[u.0 as usize];
            let blocked = (c::STATUS_DISABLED | c::STATUS_FORBIDDEN) as u32;
            // upstream evaluates `check_unique_code` (which may call a Lua function) before the location test
            if u != card
                && Some(u) != ignore
                && k.position & c::POS_FACEUP as u32 != 0
                && k.status & c::STATUS_EFFECT_ENABLED as u32 != 0
                && k.status & blocked == 0
                && k.unique_fieldid != 0
                && self.card_check_unique_code(u, card)
                && self.cards[u.0 as usize].unique_location & location != 0
            {
                return true;
            }
        }
        let (ucode, uloc) = {
            let k = &self.cards[card.0 as usize];
            (k.unique_code, k.unique_location)
        };
        let blocked = (c::STATUS_DISABLED | c::STATUS_FORBIDDEN) as u32;
        if ucode == 0 || uloc & location == 0 || self.cards[card.0 as usize].status & blocked != 0 {
            return false;
        }
        let mut found: std::collections::BTreeSet<CardId> = self
            .card_get_unique_target(card, controller, ignore)
            .into_iter()
            .collect();
        if self.card_check_unique_code(card, card) {
            found.insert(card);
        }
        found.len() >= 2
    }

    pub(crate) fn add_monster_attribute(
        &mut self,
        card: CardId,
        kind: u32,
        attribute: u32,
        race: u64,
        level: u32,
        attack: i32,
        defense: i32,
    ) -> Result<(), String> {
        use crate::types::constants as c;
        self.card_set_status(card, c::STATUS_NO_LEVEL as u32, false);
        let resets = (c::RESET_TURN_SET
            | c::RESET_TOGRAVE
            | c::RESET_REMOVE
            | c::RESET_TEMP_REMOVE
            | c::RESET_TOHAND
            | c::RESET_TODECK
            | c::RESET_OVERLAY) as u32;
        let add =
            |this: &mut Self, code: u64, value: i32, extra_reset: u32| -> Result<(), String> {
                let mut e =
                    crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
                e.kind = c::EFFECT_TYPE_SINGLE as u16;
                e.code = code as u32;
                e.value = value;
                e.flag[0] = 0x0400; // EFFECT_FLAG_CANNOT_DISABLE
                e.reset_flag = extra_reset | c::RESET_EVENT as u32 | resets;
                let id = crate::ids::EffectId(
                    u32::try_from(this.effects.len()).expect("effect count fits u32"),
                );
                e.lua = this.with_state(|l| {
                    l.register_object(crate::script::lua::ObjKind::Effect, id.0, false)
                });
                this.effects.push(e);
                this.card_add_effect(card, id).map(|_| ())
            };
        add(
            self,
            c::EFFECT_PRE_MONSTER,
            kind as i32,
            c::RESET_CHAIN as u32,
        )?;
        if attribute != 0 {
            add(self, c::EFFECT_ADD_ATTRIBUTE, attribute as i32, 0)?;
        }
        if race != 0 {
            add(self, c::EFFECT_ADD_RACE, race as i32, 0)?;
        }
        if level != 0 {
            add(self, c::EFFECT_CHANGE_LEVEL, level as i32, 0)?;
        }
        if attack != 0 {
            add(self, c::EFFECT_SET_BASE_ATTACK, attack, 0)?;
        }
        if defense != 0 {
            add(self, c::EFFECT_SET_BASE_DEFENSE, defense, 0)?;
        }
        Ok(())
    }

    pub(crate) fn reverse_in_deck(&mut self, card: CardId) {
        use crate::types::constants as c;
        if u64::from(self.cards[card.0 as usize].location) != c::LOCATION_DECK {
            return;
        }
        self.core.adjust.deck_reverse_check = true;
        let k = &mut self.cards[card.0 as usize];
        k.position = c::POS_FACEUP_DEFENSE as u32;
        let (Some(ctrl), seq, code, pos) = (k.controller, k.sequence, k.data.code, k.position)
        else {
            return;
        };
        if seq as usize + 1 == self.field.players[usize::from(ctrl.id())].main.len() {
            emit!(self, |w| {
                w.u8(c::MSG_DECK_TOP as u8)
                    .u8(ctrl.id())
                    .u32(0)
                    .u32(code)
                    .u32(pos);
            });
        }
    }

    pub(crate) fn card_hint(&mut self, card: CardId, hint: u8, value: u64) {
        self.emit_card_hint(card, hint, value);
    }

    pub(crate) fn script_card_is_summon_code_set(
        &mut self,
        card: CardId,
        scard: Option<CardId>,
        sumtype: u64,
        player: u8,
    ) -> Vec<u32> {
        Duel::card_is_summon_code_set(
            self,
            card,
            crate::card_props::SummonCtx {
                scard,
                sumtype,
                player,
            },
        )
        .into_iter()
        .collect()
    }

    pub(crate) fn card_check_equip_like(
        &mut self,
        card: CardId,
        target: CardId,
        limit_code: u32,
    ) -> bool {
        use crate::types::constants as c;
        if self
            .card_is_affected_by_effect_for(card, limit_code, target)
            .is_none()
        {
            return false;
        }
        let (u, o) = self.card_union_counts(target);
        (self
            .card_is_affected_by_effect(card, c::EFFECT_OLDUNION_STATUS as u32)
            .is_none()
            || u == 0)
            && (self
                .card_is_affected_by_effect(card, c::EFFECT_UNION_STATUS as u32)
                .is_none()
                || o == 0)
    }

    /// Upstream: `field::equip`.
    pub(crate) fn start_equip(
        &mut self,
        player: u8,
        equip_card: CardId,
        target: CardId,
        faceup: bool,
        is_step: bool,
    ) {
        self.proc.emplace(crate::processor::Unit::Equip {
            equip_player: player,
            equip_card,
            target,
            faceup,
            is_step,
        });
    }

    pub(crate) fn equip_complete(&mut self) -> bool {
        use crate::types::constants as c;
        let cards = self.core.summoning.equiping_cards.clone();
        let mut targets: Vec<CardId> = Vec::new();
        for &e in &cards {
            if self.cards[e.0 as usize].position & c::POS_FACEUP as u32 != 0 {
                self.card_enable_field_effect(e, true);
            }
            if let Some(t) = self.cards[e.0 as usize].equiping_target {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
        }
        if targets.is_empty() {
            return false;
        }
        targets.sort_unstable();
        self.adjust_instant();
        let (re, rp) = (self.core.reason_effect, self.core.reason_player);
        for t in targets {
            self.raise_single_event(
                t,
                Some(cards.clone()),
                c::EVENT_EQUIP as u32,
                re,
                0,
                rp,
                crate::chain::PLAYER_NONE,
                0,
            );
        }
        self.raise_event_cards(
            Some(cards),
            c::EVENT_EQUIP as u32,
            re,
            0,
            rp,
            crate::chain::PLAYER_NONE,
            0,
        );
        self.core.hint_timing[0] |= crate::processor::timing::EQUIP;
        self.core.hint_timing[1] |= crate::processor::timing::EQUIP;
        self.process_single_event();
        self.process_instant_event();
        true
    }

    pub(crate) fn card_equip_info(
        &self,
        card: CardId,
    ) -> (Option<CardId>, Option<CardId>, Vec<CardId>) {
        let k = &self.cards[card.0 as usize];
        (
            k.equiping_target,
            k.pre_equip_target,
            k.equiping_cards.clone(),
        )
    }

    /// Upstream: `card::get_union_count`, `card::get_old_union_count`.
    pub(crate) fn card_union_counts(&mut self, card: CardId) -> (u32, u32) {
        use crate::types::constants as c;
        let equips = self.cards[card.0 as usize].equiping_cards.clone();
        let (mut u, mut o) = (0, 0);
        for e in equips {
            if u64::from(self.cards[e.0 as usize].data.card_type) & c::TYPE_UNION == 0 {
                continue;
            }
            u += u32::from(
                self.card_is_affected_by_effect(e, c::EFFECT_UNION_STATUS as u32)
                    .is_some(),
            );
            o += u32::from(
                self.card_is_affected_by_effect(e, c::EFFECT_OLDUNION_STATUS as u32)
                    .is_some(),
            );
        }
        (u, o)
    }

    pub(crate) fn start_attack_disable(&mut self) {
        self.proc.emplace(crate::processor::Unit::AttackDisable);
    }

    pub(crate) fn battle_cards(&self) -> (Option<CardId>, Option<CardId>) {
        (self.core.battle.attacker, self.core.battle.attack_target)
    }

    pub(crate) fn card_controller(&self, card: CardId) -> u8 {
        self.cards[card.0 as usize].controller.map_or(
            crate::types::constants::PLAYER_NONE as u8,
            crate::types::Player::id,
        )
    }

    pub(crate) fn is_capable_change_control(&mut self, card: CardId) -> bool {
        self.card_is_capable_change_control(card)
    }

    pub(crate) fn is_control_can_be_changed(
        &mut self,
        card: CardId,
        ignore_mzone: bool,
        zone: u32,
    ) -> bool {
        self.card_is_control_can_be_changed(card, ignore_mzone, zone)
    }

    pub(crate) fn script_is_summonable_card(&mut self, card: CardId) -> bool {
        Duel::is_summonable_card(self, card)
    }

    pub(crate) fn add_marker_effect(&mut self, card: CardId, code: u64) -> crate::ids::EffectId {
        let mut e = crate::script::effect::EffectData::new(Some(card), crate::chain::PLAYER_NONE);
        e.kind = u16::try_from(crate::types::constants::EFFECT_TYPE_SINGLE).expect("fits");
        e.code = u32::try_from(code).expect("an effect code fits u32");
        e.flag[0] = 0x0000_0400 | 0x0004_0000; // CANNOT_DISABLE | UNCOPYABLE
        self.effects.push(e);
        let id = crate::ids::EffectId(
            u32::try_from(self.effects.len() - 1).expect("effect count fits u32"),
        );
        self.card_add_effect(card, id)
            .expect("a marker effect is always registrable");
        id
    }

    pub(crate) fn set_card_status(&mut self, card: CardId, status: u32, enabled: bool) {
        let k = &mut self.cards[card.0 as usize];
        if enabled {
            k.status |= status;
        } else {
            k.status &= !status;
        }
    }

    pub(crate) fn add_custom_counter(&mut self, id: u32, activity: u8, function: i32) -> bool {
        let Some(slot) = crate::processor::counter_index(activity) else {
            return false;
        };
        let counters = &mut self.core.counts.custom_counters[slot];
        if counters.iter().any(|(i, _)| *i == id) {
            return false;
        }
        counters.push((
            id,
            crate::processor::ActionValue {
                function,
                amount: [0; 2],
            },
        ));
        true
    }

    pub(crate) fn custom_counter_value(&self, id: u32, player: u8, activity: u8) -> u16 {
        let Some(slot) = crate::processor::counter_index(activity) else {
            return 0;
        };
        self.core.counts.custom_counters[slot]
            .iter()
            .find(|(i, _)| *i == id)
            .map_or(0, |(_, v)| v.amount[usize::from(player & 1)])
    }

    pub(crate) fn add_chain_limit(&mut self, function: i32, till_chain_end: bool) {
        let limit = crate::processor::ChainLimit {
            function,
            player: self.core.reason_player,
        };
        if till_chain_end {
            self.core.chains.chain_limit_p.push(limit);
        } else {
            self.core.chains.chain_limit.push(limit);
        }
    }

    pub(crate) fn script_change_chain_effect(&mut self, chaincount: u8, replacement: i32) {
        Self::change_chain_effect(self, chaincount, replacement);
    }

    pub(crate) fn script_negate_related_chain(
        &mut self,
        card: CardId,
        reset_flag: u32,
    ) -> Result<(), String> {
        Self::negate_related_chain(self, card, reset_flag)
    }

    pub(crate) fn script_negate_chain(&mut self, chaincount: u8) -> bool {
        Self::negate_chain(self, chaincount)
    }

    pub(crate) fn script_disable_chain(&mut self, chaincount: u8) -> bool {
        Self::disable_chain(self, chaincount)
    }

    pub(crate) fn script_is_chain_disablable(&mut self, chaincount: u8) -> bool {
        !self.core.chains.chain_solving || Self::is_chain_disablable(self, chaincount)
    }

    /// Upstream: `field::check_lp_cost`.
    pub(crate) fn check_lp_cost(&mut self, player: u8, cost: u32) -> bool {
        use crate::types::constants as c;
        let mut val = cost as i32;
        let reason_effect = self.core.reason_effect;
        for peff in self.filter_player_effect(player, c::EFFECT_LPCOST_CHANGE) {
            val = self.effect_get_value_args(
                peff,
                &[
                    crate::effects::CArg::Effect(reason_effect),
                    crate::effects::CArg::Int(i64::from(player)),
                    crate::effects::CArg::Int(i64::from(val)),
                ],
            ) as i32;
        }
        if val <= 0 {
            return true;
        }
        let evt = crate::chain::TEvent {
            event_cards: None,
            event_player: player,
            event_value: cost,
            reason: 0,
            reason_effect,
            reason_player: player,
            ..Default::default()
        };
        if self.effect_replace_check(c::EFFECT_LPCOST_REPLACE as u32, &evt) {
            return true;
        }
        val <= self.field.players[usize::from(player)].lp
    }

    pub(crate) fn life_points(&self, player: u8) -> Option<i32> {
        self.field
            .players
            .get(usize::from(player))
            .filter(|_| player < 2)
            .map(|p| p.lp)
    }

    pub(crate) fn set_life_points(&mut self, player: u8, lp: i32) {
        self.field.players[usize::from(player)].lp = lp;
        emit!(self, |w| {
            w.u8(c::MSG_LPUPDATE as u8)
                .u8(player)
                .u32(lp.cast_unsigned());
        });
    }

    pub(crate) fn turn_id_by_player(&self, player: u8) -> i16 {
        self.infos.turn_id_by_player[usize::from(player)]
    }

    pub(crate) fn turn_state(&self) -> (u8, u32, u32) {
        (
            self.infos.turn_player.id(),
            self.infos.turn_id,
            self.infos.phase,
        )
    }

    pub(crate) fn field_cards(&self, player: u8, location1: u16, location2: u16) -> Vec<CardId> {
        self.filter_field_card(player, location1, location2)
    }

    pub(crate) fn card(&self, card: CardId) -> Option<&Card> {
        self.cards.get(card.0 as usize)
    }

    pub(crate) fn card_handle(&self, card: CardId) -> crate::script::lua::ObjHandle {
        self.cards
            .get(card.0 as usize)
            .map(|c| c.lua.clone())
            .unwrap_or_default()
    }

    pub(crate) fn group_handle(&self, group: crate::ids::GroupId) -> crate::script::lua::ObjHandle {
        self.groups
            .get(group.0 as usize)
            .map(|g| g.lua.clone())
            .unwrap_or_default()
    }
}

/// Where `field::get_chain` found a link: `core.chains.current_chain` or `core.chains.continuous_chain`.
#[derive(Clone, Copy)]
pub(crate) enum ChainSlot {
    Current(usize),
    Continuous(usize),
}

impl Duel {
    /// `field::get_draw_count`: the draw-per-turn value, raised by `EFFECT_DRAW_COUNT` effects (0 stops it).
    pub(crate) fn get_draw_count(&mut self, player: u8) -> i32 {
        let mut count = self.players[usize::from(player)].draw_per_turn as i32;
        for e in self.filter_player_effect(player, crate::types::constants::EFFECT_DRAW_COUNT) {
            let v = self.effect_get_value(e, None, &[]) as i32;
            if v == 0 {
                return 0;
            }
            count = count.max(v);
        }
        count
    }

    /// Starts a builder.
    pub fn builder(host: impl Host + 'static) -> DuelBuilder {
        DuelBuilder::new(host)
    }

    /// Number of cards created.
    #[must_use]
    pub fn card_count(&self) -> usize {
        self.cards.len()
    }

    /// The configured rule flags.
    #[must_use]
    pub fn flags(&self) -> u64 {
        self.field.options
    }

    /// The configuration of one player.
    #[must_use]
    pub fn player_config(&self, who: Player) -> PlayerConfig {
        self.players[usize::from(who.id())]
    }

    /// Draws from the duel's RNG; exposed so the generator can be checked against the oracle.
    pub fn next_random(&mut self, lo: i32, hi: i32) -> i32 {
        self.record_input(crate::record::Input::Random { lo, hi });
        self.rng.next_in_range(lo, hi)
    }

    /// Runs a script in the duel's interpreter; errors go to the host log. Upstream:
    /// `OCG_LoadScript`.
    pub fn load_script(&mut self, name: &str, source: &[u8]) -> bool {
        self.record_input(crate::record::Input::LoadScript {
            name: name.to_owned(),
            source: source.into(),
        });
        let mut errors = Vec::new();
        let ok = self
            .run_script(|lua| lua.load_script(source, name, &mut |m| errors.push(m.to_owned())));
        self.free_collected_groups();
        for e in errors {
            self.host.log(LogKind::Error, &e);
        }
        ok
    }

    /// Upstream: `interpreter::load_card_script(code)` as `call_code_function` does it first: when `c<code>` is not a global
    /// yet, creates the class table and reads `c<code>.lua` (a missing script leaves an empty class).
    fn ensure_card_class(&mut self, code: u32) {
        let source = self
            .host
            .load_script(&format!("c{code}.lua"))
            .map(Cow::into_owned);
        let errors = std::cell::RefCell::new(Vec::new());
        let body = |lua: &mut crate::script::lua::State| {
            let mut read = |state: &mut crate::script::lua::State, name: &str| match &source {
                Some(bytes) => {
                    state.load_script(bytes, name, &mut |m| errors.borrow_mut().push(m.to_owned()))
                }
                None => false,
            };
            lua.load_card_script(code, &mut read);
            lua.pop_card_table();
        };
        if self.lua.is_some() {
            self.run_script(body);
        } else {
            let mut view = self.lua_ref.state_view();
            body(&mut view);
        }
        for e in errors.into_inner() {
            self.host.log(LogKind::Error, &e);
        }
    }

    /// Loads the card's class script and runs its `initial_effect`. Upstream: the script half of
    /// `interpreter::register_card`.
    fn run_card_script(&mut self, id: CardId, script: u32) {
        let source = self
            .host
            .load_script(&format!("c{script}.lua"))
            .map(Cow::into_owned);
        let (handle, code, card_type) = {
            let card = &self.cards[id.0 as usize];
            (
                card.lua.clone(),
                card.data.code,
                u64::from(card.data.card_type),
            )
        };
        let forced = card_type & c::TYPE_NORMAL == 0 || card_type & c::TYPE_PENDULUM != 0;
        let initializing = u32::try_from(c::STATUS_INITIALIZING).expect("status bit fits u32");
        self.cards[id.0 as usize].status |= initializing;
        let errors = std::cell::RefCell::new(Vec::new());
        let body = |lua: &mut crate::script::lua::State| {
            let mut read = |state: &mut crate::script::lua::State, name: &str| match &source {
                Some(bytes) => {
                    state.load_script(bytes, name, &mut |m| errors.borrow_mut().push(m.to_owned()))
                }
                None => false,
            };
            lua.attach_card_class(&handle, script, &mut read);
            lua.call_card_function(&handle, code, "initial_effect", forced, &mut |m| {
                errors.borrow_mut().push(m.to_owned())
            });
        };
        if self.lua.is_some() {
            self.run_script(body);
        } else {
            // inside a native function (a puzzle script calling `Debug.AddCard`): the duel is already lent to Lua
            let mut view = self.lua_ref.state_view();
            body(&mut view);
        }
        self.cards[id.0 as usize].status &= !initializing;
        for e in errors.into_inner() {
            self.host.log(LogKind::Error, &e);
        }
    }

    /// Runs `f` with a reference for core-initiated Lua calls. Works both at the top level
    /// (the duel is lent for the duration) and re-entrantly from inside a native function (the
    /// duel is already lent, and the call runs on the thread that is running).
    pub(crate) fn with_lua<R>(&mut self, f: impl FnOnce(&crate::script::lua::LuaRef) -> R) -> R {
        let lua = self.lua_ref.clone();
        if lua.is_lent() {
            return f(&lua);
        }
        let mut handle = crate::script::lua::DuelHandle::new(self);
        let r = lua.lend(&mut handle, || f(&lua));
        drop(handle);
        // upstream restores `Card.AssumeProperty` values when the outermost call returns
        if lua.call_depth() == 0 {
            self.assume_reset();
        }
        r
    }

    /// One line per registered effect that has a handler: type, code, flags, count limit, reset,
    /// range and whether the processor supports it. For probes and diagnostics.
    #[must_use]
    pub fn registered_effects_summary(&self) -> Vec<String> {
        self.effects
            .iter()
            .enumerate()
            .filter(|(_, e)| e.handler.is_some())
            .map(|(i, e)| {
                format!(
                    "type={:#x} code={} flag={:#x}/{:#x} count={} reset={:#x} range={:#x} supported={}",
                    e.kind, e.code, e.flag[0], e.flag[1], e.count_limit_max, e.reset_flag, e.range,
                    self.effect_is_supported(crate::ids::EffectId(u32::try_from(i).expect("effect count fits u32")))
                )
            })
            .collect()
    }

    /// Upstream script functions that scripts called which are not ported yet.
    #[must_use]
    pub fn unported_calls(&self) -> &[String] {
        &self.unported_calls
    }

    /// Runs `f` with the interpreter: the duel's own state, or (while a native function runs and the state is moved out
    /// for it) a non-owning view of the running thread.
    pub(crate) fn with_state<R>(
        &mut self,
        f: impl FnOnce(&mut crate::script::lua::State) -> R,
    ) -> R {
        match self.lua.as_mut() {
            Some(l) => f(l),
            None => {
                let mut view = self.lua_ref.state_view();
                f(&mut view)
            }
        }
    }

    pub(crate) fn lua_mut(&mut self) -> &mut crate::script::lua::State {
        self.lua
            .as_mut()
            .expect("the interpreter is only taken out during run_script")
    }

    /// Upstream: `duel::new_effect` registers every effect with the interpreter. Gives the effect just pushed on `effects`
    /// its Lua object when the interpreter is at hand; inside a native function (the interpreter is lent out) the script
    /// layer creates the object when the effect first becomes visible (`script::card::effect_object`).
    pub(crate) fn register_pushed_effect(&mut self) {
        if self.lua.is_none() {
            return;
        }
        let id = self.effects.len() - 1;
        let handle = self.with_state(|l| {
            l.register_object(
                crate::script::lua::ObjKind::Effect,
                u32::try_from(id).expect("effect count fits u32"),
                false,
            )
        });
        self.effects[id].lua = handle;
    }

    /// Runs `f` with the interpreter while this duel is lent to native functions. The
    /// interpreter is moved out of the duel meanwhile, and `f` gets no duel reference, so the
    /// only path to the duel during `f` is the lent handle.
    pub(crate) fn run_script<R>(
        &mut self,
        f: impl FnOnce(&mut crate::script::lua::State) -> R,
    ) -> R {
        let mut lua = self.lua.take().expect("run_script is not re-entered");
        let mut handle = crate::script::lua::DuelHandle::new(self);
        let r = lua.lend(&mut handle, f);
        drop(handle);
        self.lua = Some(lua);
        r
    }

    /// Value of a global integer in the interpreter, if it holds one.
    pub fn script_global_integer(&mut self, name: &str) -> Option<i64> {
        self.lua_mut().global_integer(name)
    }

    /// The host this duel was built with.
    pub fn host_mut(&mut self) -> &mut dyn Host {
        &mut *self.host
    }

    /// Creates a card and places it. Upstream: `OCG_DuelNewCard`.
    ///
    /// Like the C++, a request naming more than one location, or a zone that is already in use,
    /// is ignored (no card is created) and reported as success.
    ///
    /// A location without a list (`LOCATION_OVERLAY`, the field zones, 0) is accepted like
    /// upstream: the card is created and controlled but joins no zone list.
    ///
    /// # Errors
    /// [`BuildError::Unsupported`] when the zone sequence is out of range.
    /// Upstream: `duel::new_card` (allocation, `read_card`, registration with the interpreter).
    pub fn new_card(&mut self, info: NewCard) -> Result<(), BuildError> {
        self.record_input(crate::record::Input::NewCard(info));
        if info.location.bits().count_ones() > 1 {
            return Ok(());
        }
        if info.duelist != 0 {
            // another duelist of a tag team: only its deck and Extra Deck exist until `tag_swap`
            if !matches!(info.location.bits(), field::DECK | field::EXTRA) {
                return Ok(());
            }
            let data = self.host.card_data(info.code).unwrap_or(CardData {
                code: info.code,
                ..CardData::default()
            });
            let script = crate::card::script_code(&data);
            let id = CardId(u32::try_from(self.cards.len()).expect("card count fits u32"));
            let mut card = Card::new(data, info.team);
            card.lua = self
                .with_state(|l| l.register_object(crate::script::lua::ObjKind::Card, id.0, false));
            card.location = info.location.bits();
            card.controller = Some(info.team);
            card.position = c::POS_FACEDOWN_DEFENSE as u32;
            self.cards.push(card);
            if info.code != 0 {
                self.run_card_script(id, script);
            }
            let slot = usize::from(info.duelist);
            let pf = &mut self.field.players[usize::from(info.team.id())];
            if pf.extra_lists_main.len() < slot {
                pf.extra_lists_main.resize(slot, Vec::new());
                pf.extra_lists_extra.resize(slot, Vec::new());
                pf.extra_lists_hand.resize(slot, Vec::new());
                pf.extra_extra_p_count.resize(slot, 0);
            }
            let list = if info.location.bits() == field::DECK {
                &mut pf.extra_lists_main[slot - 1]
            } else {
                &mut pf.extra_lists_extra[slot - 1]
            };
            list.push(id);
            self.cards[id.0 as usize].sequence = u32::try_from(list.len() - 1).expect("fits");
            return Ok(());
        }
        let loc = info.location.bits();
        // Upstream has no location whitelist: `OCG_DuelNewCard` creates the card whenever
        // `is_location_useable` accepts the slot, and `field::add_card` leaves it in no list
        // for locations without one (`LOCATION_OVERLAY`, the field zones, 0).
        if info.sequence > 31
            || (loc == field::MZONE && info.sequence > 6)
            || (loc == field::SZONE && info.sequence > 7)
        {
            return Err(BuildError::Unsupported("zone sequence out of range"));
        }
        if !self
            .field
            .is_location_useable(info.controller, loc, info.sequence)
        {
            return Ok(());
        }
        let data = self.host.card_data(info.code).unwrap_or(CardData {
            code: info.code,
            ..CardData::default()
        });
        // The C++ loads the script of the alias for alternate prints (see `script_code`).
        let script = crate::card::script_code(&data);
        let id = CardId(u32::try_from(self.cards.len()).expect("card count fits u32"));
        let mut card = Card::new(data, info.team);
        card.lua =
            self.with_state(|l| l.register_object(crate::script::lua::ObjKind::Card, id.0, false));
        self.cards.push(card);
        if info.code != 0 {
            self.run_card_script(id, script);
        }
        let placed = self.place_card(info.controller, id, loc, info.sequence);
        self.cards[id.0 as usize].position = u32::from(info.position.bits());
        if placed {
            // `enable_field_effect(true)` for cards in a non-field location or faceup on the field;
            // it also renumbers the effects that are in range.
            let faceup = self.cards[id.0 as usize].position & (c::POS_FACEUP as u32) != 0;
            if loc & field::ONFIELD == 0 || faceup {
                self.card_enable_field_effect(id, true);
                self.adjust_instant();
            }
            if loc == field::MZONE {
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.cards[id.0 as usize].status |= c::STATUS_PROC_COMPLETE as u32;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn place_card_for_test(&mut self, id: CardId) -> bool {
        self.unplace_card(id);
        self.place_card(Player::One, id, field::MZONE, 0)
    }

    /// Fork extension, the player query: what `team` may do now, as the player-level checks the scripts make
    /// (`Duel.IsPlayerCanSummon(p)`, `Duel.CanPlayerSetMonster(p)`, `Duel.IsPlayerCanSpecialSummon(p)`) and the
    /// Normal Summons / Sets left this turn (`field::get_summon_count_limit` less the turn's count; the additional
    /// summon granted to some cards, `EFFECT_EXTRA_SUMMON_COUNT`, is `extra_summons`). `None` for a team that is not a
    /// player. Read-only: it runs the checks the scripts run (effect values and conditions), changes no duel
    /// state, draws nothing from the RNG and writes no message.
    pub fn query_player(&mut self, team: u8) -> Option<PlayerQuery> {
        use crate::types::constants as c;
        let player = Player::from_id(team)?.id();
        let limit = self.summon_count_limit(player);
        let used = self.core.summoning.summon_count[usize::from(player)];
        let extra_summons = u32::from(
            !self.core.summoning.extra_summon[usize::from(player)] && {
                let pf = &self.field.players[usize::from(player)];
                let cards: Vec<CardId> = pf
                    .list(field::HAND)
                    .map(|l| l.to_vec())
                    .unwrap_or_default()
                    .into_iter()
                    .chain(pf.mzone.iter().flatten().copied())
                    .collect();
                cards.into_iter().any(|id| {
                    self.card_is_affected_by_effect(id, c::EFFECT_EXTRA_SUMMON_COUNT as u32)
                        .is_some()
                })
            },
        );
        Some(PlayerQuery {
            can_summon: self.player_can_action(player, c::EFFECT_CANNOT_SUMMON),
            can_set: self.player_can_action(player, c::EFFECT_CANNOT_MSET),
            can_special_summon: self.player_can_spsummon_any(player),
            summons_left: limit.saturating_sub(used),
            extra_summons,
        })
    }

    /// Fork extension, the hand place query (md A17, the md client's `Engine.GetPosMaskOfThisHand`): while `team`
    /// answers `MSG_SELECT_IDLECMD`, the zones the hand card's command `response` (the value that would answer the
    /// prompt: `kind | index << 16`, kind 0 Normal Summon, 1 Special Summon by procedure, 3 monster Set, 4 Spell / Trap
    /// Set, 5 activation of an `EFFECT_TYPE_ACTIVATE` effect) would offer at `move_to_field`'s place step. While `team`
    /// answers `MSG_SELECT_BATTLECMD`, the same for that prompt's activations (kind 0).
    ///
    /// Kind 1 also answers for a card in `team`'s Extra Deck (md A18, `Engine.GetPosMaskOfThisSummon`): the zones open
    /// to it on the field as it stands.
    ///
    /// `None` when the duel does not wait for such a prompt, the command is not a hand card's (nor an Extra Deck
    /// card's Special Summon, or not one of these kinds), an Extra Deck card has no open zone before its materials
    /// leave, the place step would make no prompt now (no usable zone, a Pendulum card with no usable
    /// Pendulum Zone), an `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE` may hand the pick to the other player, a procedure is an
    /// `EFFECT_SPSUMMON_PROC_G`, or one of the command's ways makes no prompt. See [`HandPlaceKind`] for the rest.
    /// Read-only: it runs the checks the command's path runs (procedure conditions, zone values), changes no duel
    /// state, draws nothing from the RNG and writes no message.
    pub fn query_hand_place(&mut self, team: u8, response: i32) -> Option<HandPlace> {
        self.hand_place(team, response)
    }

    /// Number of cards in a location. Upstream: `OCG_DuelQueryCount`.
    #[must_use]
    pub fn query_count(&self, team: u8, location: u32) -> u32 {
        let Some(player) = Player::from_id(team) else {
            return 0;
        };
        if location.count_ones() != 1 {
            return 0;
        }
        let pf = &self.field.players[usize::from(player.id())];
        let Ok(loc) = u8::try_from(location) else {
            return 0;
        };
        if let Some(list) = pf.list(loc) {
            return u32::try_from(list.len()).unwrap_or(0);
        }
        let occupied =
            |slots: &[Option<CardId>]| u32::try_from(slots.iter().flatten().count()).unwrap_or(0);
        match loc {
            field::MZONE => occupied(&pf.mzone),
            field::SZONE => occupied(&pf.szone),
            _ => 0,
        }
    }

    /// Upstream: `field::get_overlay_count`: the number of Xyz Materials attached to the monsters of the given players (or
    /// to the cards of `group`), not counting monsters that are being Summoned.
    pub(crate) fn overlay_count(
        &self,
        player: u8,
        own: bool,
        oppo: bool,
        group: Option<Vec<CardId>>,
    ) -> usize {
        self.overlay_cards_of(player, own, oppo, group).len()
    }

    /// Upstream: `field::get_overlay_group`.
    pub(crate) fn overlay_cards_of(
        &self,
        player: u8,
        own: bool,
        oppo: bool,
        group: Option<Vec<CardId>>,
    ) -> Vec<CardId> {
        use crate::types::constants as c;
        let busy = (c::STATUS_SUMMONING | c::STATUS_SPSUMMON_STEP) as u32;
        let holders: Vec<CardId> = match group {
            Some(g) => g,
            None => (0..2usize)
                .filter(|&i| {
                    (i == usize::from(player) && own) || (i == 1 - usize::from(player) && oppo)
                })
                .flat_map(|i| {
                    self.field.players[i]
                        .mzone
                        .iter()
                        .flatten()
                        .copied()
                        .collect::<Vec<_>>()
                })
                .collect(),
        };
        let mut out: Vec<CardId> = holders
            .into_iter()
            .filter(|h| self.cards[h.0 as usize].status & busy == 0)
            .flat_map(|h| self.cards[h.0 as usize].xyz_materials.clone())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// `card::get_attribute` and `card::get_race` for a query: the live getters, as upstream calls them.
    fn query_props(&mut self, id: CardId, flags: u32) -> (u32, u64, [u32; 2], u32, (u32, u32, u8)) {
        // `QUERY_ALIAS` reports `get_code()`, the name after the code effects (upstream evaluates it only when requested)
        let code = if flags & crate::types::constants::QUERY_ALIAS as u32 != 0 {
            self.card_get_code(id)
        } else {
            0
        };
        let attribute = self.card_get_attribute(id) as u32;
        let race = self.card_get_race(id);
        let scales = [
            self.card_get_scale(id, true),
            self.card_get_scale(id, false),
        ];
        let link = if flags & crate::types::constants::QUERY_LINK as u32 != 0 {
            (self.card_get_link(id), self.card_get_link_marker(id), 0)
        } else {
            (0, 0, 0)
        };
        let link = (
            link.0,
            link.1,
            u8::from(
                flags & crate::types::constants::QUERY_IS_HIDDEN as u32 != 0
                    && self
                        .card_is_affected_by_effect(
                            id,
                            crate::types::constants::EFFECT_DARKNESS_HIDE as u32,
                        )
                        .is_some(),
            ),
        );
        (attribute, race, scales, code, link)
    }

    /// `card::get_type` for a query: the unconditional, plain-valued type effects (`Duel.Equip`'s
    /// type change; the support gate admits no others) applied to the printed type.
    fn query_type(&mut self, id: CardId) -> u32 {
        use crate::types::constants as c;
        let k = &self.cards[id.0 as usize];
        if k.location == field::SZONE && k.pzone {
            return (c::TYPE_PENDULUM + c::TYPE_SPELL) as u32;
        }
        // upstream `card::get_infos` reports `get_type()`: single, aura and equip type effects all apply
        self.card_get_type(id)
    }

    /// Fork extension, `QUERY_CANNOT_ATTACK`: effects forbid this face-up Monster Zone monster to attack. Upstream (fork): `card::get_infos`
    /// (the conditions of `is_capable_attack` minus the position and skip-battle-phase terms). Read-only.
    fn query_cannot_attack(&mut self, id: CardId) -> bool {
        use crate::types::constants as c;
        let k = &self.cards[id.0 as usize];
        if k.location != field::MZONE
            || u64::from(k.position) & c::POS_FACEUP == 0
            || u64::from(self.card_get_type(id)) & c::TYPE_MONSTER == 0
        {
            return false;
        }
        self.card_is_affected_by_effect(id, c::EFFECT_FORBIDDEN as u32)
            .is_some()
            || ((self
                .card_is_affected_by_effect(id, c::EFFECT_CANNOT_ATTACK as u32)
                .is_some()
                || self
                    .card_is_affected_by_effect(id, c::EFFECT_ATTACK_DISABLED as u32)
                    .is_some())
                && self
                    .card_is_affected_by_effect(id, c::EFFECT_UNSTOPPABLE_ATTACK as u32)
                    .is_none())
    }

    /// Fork extension, `QUERY_EFFECT_FLAGS` (md A9): the card's status flags in the md client's numbering
    /// ([`card_flags`], the bits of its card info status icons, texts `IDS_DUEL` 141..148). Each flag is the
    /// engine's own state for the icon's text:
    /// - [`card_flags::NEGATED`] "the effect is negated, or cannot be activated": `STATUS_DISABLED`, or an
    ///   `EFFECT_CANNOT_TRIGGER` on the card;
    /// - [`card_flags::CANNOT_REVIVE`] "not Special Summoned correctly": an `EFFECT_REVIVE_LIMIT` monster without
    ///   `STATUS_PROC_COMPLETE` where that limit forbids every Special Summon (GY, banished, Spell & Trap Zone:
    ///   the test of `is_can_be_special_summoned`);
    /// - [`card_flags::FUSION_MATERIAL`] / [`card_flags::SYNCHRO_MATERIAL`]: its last move was as that material
    ///   (`REASON_MATERIAL` with `REASON_FUSION` / `REASON_SYNCHRO`);
    /// - [`card_flags::CANNOT_ATTACK`]: as `QUERY_CANNOT_ATTACK`;
    /// - [`card_flags::TEMPORARY_BANISH`] "temporarily banished": banished with `REASON_TEMPORARY` (it returns, as
    ///   `Duel.ReturnToField`);
    /// - [`card_flags::HAND_OPEN`] "hand is disclosed": in the hand and public (face up or `EFFECT_PUBLIC`);
    /// - [`card_flags::BY_BATTLE`] "destroyed in battle": its last move was a destruction by battle
    ///   (`REASON_DESTROY` with `REASON_BATTLE`).
    ///
    /// Read-only.
    fn query_effect_flags(&mut self, id: CardId) -> u32 {
        use crate::types::constants as c;
        let (status, reason, loc) = {
            let k = &self.cards[id.0 as usize];
            (u64::from(k.status), u64::from(k.reason), k.location)
        };
        let both = |a: u64, b: u64| reason & a != 0 && reason & b != 0;
        let mut f = 0;
        if status & c::STATUS_DISABLED != 0
            || self
                .card_is_affected_by_effect(id, c::EFFECT_CANNOT_TRIGGER as u32)
                .is_some()
        {
            f |= card_flags::NEGATED;
        }
        if loc & (field::GRAVE | field::REMOVED | field::SZONE) != 0
            && status & c::STATUS_PROC_COMPLETE == 0
            && self
                .card_is_affected_by_effect(id, c::EFFECT_REVIVE_LIMIT as u32)
                .is_some()
        {
            f |= card_flags::CANNOT_REVIVE;
        }
        if both(c::REASON_MATERIAL, c::REASON_FUSION) {
            f |= card_flags::FUSION_MATERIAL;
        }
        if both(c::REASON_MATERIAL, c::REASON_SYNCHRO) {
            f |= card_flags::SYNCHRO_MATERIAL;
        }
        if self.query_cannot_attack(id) {
            f |= card_flags::CANNOT_ATTACK;
        }
        if loc == field::REMOVED && reason & c::REASON_TEMPORARY != 0 {
            f |= card_flags::TEMPORARY_BANISH;
        }
        if loc == field::HAND
            && (u64::from(self.cards[id.0 as usize].position) & c::POS_FACEUP != 0
                || self.query_is_public_effect(id))
        {
            f |= card_flags::HAND_OPEN;
        }
        if both(c::REASON_DESTROY, c::REASON_BATTLE) {
            f |= card_flags::BY_BATTLE;
        }
        f
    }

    /// The stats a query reports for a card with stat or level effects; `None` for the printed values.
    fn query_stats(&mut self, id: CardId) -> Option<[i32; 6]> {
        use crate::types::constants as c;
        let codes = [
            c::EFFECT_UPDATE_ATTACK,
            c::EFFECT_SET_ATTACK,
            c::EFFECT_SET_ATTACK_FINAL,
            c::EFFECT_UPDATE_DEFENSE,
            c::EFFECT_SET_DEFENSE,
            c::EFFECT_SET_DEFENSE_FINAL,
            c::EFFECT_REVERSE_UPDATE,
            c::EFFECT_SWAP_AD,
            c::EFFECT_SWAP_BASE_AD,
            c::EFFECT_UPDATE_LEVEL,
            c::EFFECT_UPDATE_RANK,
            c::EFFECT_CHANGE_RANK,
            c::EFFECT_CHANGE_LEVEL,
            c::EFFECT_CHANGE_LEVEL_FINAL,
            c::EFFECT_CHANGE_RANK_FINAL,
            c::EFFECT_SET_BASE_ATTACK,
            c::EFFECT_SET_BASE_DEFENSE,
            c::EFFECT_SWAP_ATTACK_FINAL,
            c::EFFECT_SWAP_DEFENSE_FINAL,
        ];
        // upstream always runs the getters; the printed values stand in only when no stat effect applies: a single, aura or equip effect of these
        // codes, or an equip, target or Xyz-material source
        let k = &self.cards[id.0 as usize];
        let mut any = !k.equiping_cards.is_empty()
            || !k.target_owner.is_empty()
            || !k.xyz_materials.is_empty()
            || codes.iter().any(|&code| {
                !k.effects.single.range(code as u32).is_empty()
                    || !self.field.effects.aura.range(code as u32).is_empty()
                    || !self.equip_source_effects(id, code as u32).is_empty()
            });
        // a card that became a monster through a type effect (a Trap Monster) reports the monster level, which is at least 1
        any |= u64::from(self.cards[id.0 as usize].data.card_type) & c::TYPE_MONSTER == 0
            && u64::from(self.query_type(id)) & c::TYPE_MONSTER != 0;
        any.then(|| {
            [
                self.card_get_level(id).cast_signed(),
                self.card_get_rank(id).cast_signed(),
                self.card_get_attack(id),
                self.card_get_defense(id),
                self.card_get_base_attack(id),
                self.card_get_base_defense(id),
            ]
        })
    }

    /// Upstream: the `EFFECT_PUBLIC` term of `is_public` in `card::get_infos`.
    fn query_is_public_effect(&mut self, id: CardId) -> bool {
        let loc = self.cards[id.0 as usize].location;
        loc & (field::HAND | field::ONFIELD) != 0
            && self
                .card_is_affected_by_effect(id, c::EFFECT_PUBLIC as u32)
                .is_some()
    }

    /// Query one card. Upstream: `OCG_DuelQuery`. Returns `None` when there is no such card
    /// (or the location is invalid).
    #[must_use]
    pub fn query_card(
        &mut self,
        team: u8,
        location: u32,
        sequence: u32,
        flags: u32,
    ) -> Option<Vec<u8>> {
        #[allow(clippy::cast_possible_truncation)]
        let overlay = c::LOCATION_OVERLAY as u32;
        if (location & !overlay).count_ones() != 1 {
            return None;
        }
        // Upstream resolves an overlay query with `get_field_card(con, loc & LOCATION_OVERLAY, seq)`, i.e. with the
        // location `0x80` alone, which `get_field_card` never matches: the answer is always "no card", whatever the
        // overlay sequence (the oracle comparison in `messages_x3_vs_oracle.rs` pins this).
        if location & overlay != 0 {
            return None;
        }
        let player = Player::from_id(team)?;
        // `get_field_card` also accepts the zone aliases (monster/spell/extra-monster/field/pendulum zones).
        let id = self.field_card_at(player.id(), u16::try_from(location).ok()?, sequence)?;
        let mut w = Writer::new();
        let related = self.is_related_to_chains(id) || self.query_is_public_effect(id);
        let stats = self.query_stats(id);
        let cannot_attack =
            flags & crate::card::QUERY_CANNOT_ATTACK != 0 && self.query_cannot_attack(id);
        let effect_flags = if flags & crate::card::QUERY_EFFECT_FLAGS != 0 {
            self.query_effect_flags(id)
        } else {
            0
        };
        let props = self.query_props(id, flags);
        let qtype = self.query_type(id);
        self.cards[id.0 as usize].write_infos(
            flags,
            related,
            self.cards[id.0 as usize]
                .reason_card
                .map(|r| &self.cards[r.0 as usize]),
            self.cards[id.0 as usize]
                .equiping_target
                .map(|t| &self.cards[t.0 as usize]),
            qtype,
            props,
            stats,
            cannot_attack,
            effect_flags,
            &self.cards[id.0 as usize]
                .target_cards
                .iter()
                .map(|t| &self.cards[t.0 as usize])
                .collect::<Vec<_>>(),
            &self.cards[id.0 as usize]
                .xyz_materials
                .iter()
                .map(|t| self.cards[t.0 as usize].data.code)
                .collect::<Vec<_>>(),
            &mut w,
        );
        Some(w.finish())
    }

    /// Upstream: `field::get_chain`: `0` is the newest link of `continuous_chain` while the reason effect is a continuous
    /// effect (`Duel.GetFirstTarget` inside a replace effect), otherwise the last link of `current_chain`; a count out of
    /// range is the last link too.
    pub(crate) fn chain_index(&self, chain_count: u32) -> Option<ChainSlot> {
        let ct = chain_count as u8; // upstream narrows to `uint8_t`
        if ct == 0
            && !self.core.chains.continuous_chain.is_empty()
            && self.core.reason_effect.is_some_and(|e| {
                u64::from(self.effects[e.0 as usize].kind) & c::EFFECT_TYPE_CONTINUOUS != 0
            })
        {
            return Some(ChainSlot::Continuous(
                self.core.chains.continuous_chain.len() - 1,
            ));
        }
        let n = self.core.chains.current_chain.len();
        if n == 0 {
            return None;
        }
        Some(ChainSlot::Current(if ct == 0 || usize::from(ct) > n {
            n - 1
        } else {
            usize::from(ct) - 1
        }))
    }

    pub(crate) fn chain_at(&self, slot: ChainSlot) -> &crate::chain::Chain {
        match slot {
            ChainSlot::Current(i) => &self.core.chains.current_chain[i],
            ChainSlot::Continuous(i) => &self.core.chains.continuous_chain[i],
        }
    }

    pub(crate) fn chain_at_mut(&mut self, slot: ChainSlot) -> &mut crate::chain::Chain {
        match slot {
            ChainSlot::Current(i) => &mut self.core.chains.current_chain[i],
            ChainSlot::Continuous(i) => &mut self.core.chains.continuous_chain[i],
        }
    }

    /// Upstream: `card::is_related_to_chains`: the card is `STATUS_CHAINING` and a chain link it
    /// owns still relates to it.
    fn is_related_to_chains(&self, id: CardId) -> bool {
        let card = &self.cards[id.0 as usize];
        card.status & c::STATUS_CHAINING as u32 != 0
            && self.core.chains.current_chain.iter().any(|ch| {
                self.effect_get_handler(ch.triggering_effect) == Some(id)
                    && card
                        .relate_effect
                        .iter()
                        .any(|&(e, _)| e == ch.triggering_effect)
            })
    }

    /// Query every card in a location. Upstream: `OCG_DuelQueryLocation`.
    ///
    /// The result is the concatenated card infos (an empty zone slot is a zero `i16`), prefixed
    /// with their total byte length. Invalid arguments give an empty buffer, as in the C++.
    #[must_use]
    pub fn query_location(&mut self, team: u8, location: u32, flags: u32) -> Vec<u8> {
        #[allow(clippy::cast_possible_truncation)]
        let overlay = c::LOCATION_OVERLAY as u32;
        let Some(player) = Player::from_id(team) else {
            return Vec::new();
        };
        if (location & !overlay).count_ones() != 1 {
            return Vec::new();
        }
        let mut body = Writer::new();
        if location & overlay != 0 {
            body.i16(0);
        } else if let Ok(loc) = u8::try_from(location) {
            let ids: Vec<CardId> = {
                let pf = &self.field.players[usize::from(player.id())];
                match loc {
                    field::MZONE => pf.mzone.iter().flatten().copied().collect(),
                    field::SZONE => pf.szone.iter().flatten().copied().collect(),
                    _ => pf.list(loc).map(|l| l.to_vec()).unwrap_or_default(),
                }
            };
            let props: std::collections::HashMap<
                CardId,
                (u32, u64, [u32; 2], u32, (u32, u32, u8)),
            > = ids
                .iter()
                .map(|&id| (id, self.query_props(id, flags)))
                .collect();
            let types: std::collections::HashMap<CardId, u32> =
                ids.iter().map(|&id| (id, self.query_type(id))).collect();
            let publics: std::collections::HashSet<CardId> = ids
                .iter()
                .copied()
                .filter(|&id| self.query_is_public_effect(id))
                .collect();
            let cannot: std::collections::HashSet<CardId> = ids
                .iter()
                .copied()
                .filter(|&id| {
                    flags & crate::card::QUERY_CANNOT_ATTACK != 0 && self.query_cannot_attack(id)
                })
                .collect();
            let effect_flags: std::collections::HashMap<CardId, u32> =
                if flags & crate::card::QUERY_EFFECT_FLAGS != 0 {
                    ids.iter()
                        .map(|&id| (id, self.query_effect_flags(id)))
                        .collect()
                } else {
                    std::collections::HashMap::new()
                };
            let stats: std::collections::HashMap<CardId, [i32; 6]> = ids
                .into_iter()
                .filter_map(|id| self.query_stats(id).map(|s| (id, s)))
                .collect();
            let pf = &self.field.players[usize::from(player.id())];
            let mut one = |slot: Option<CardId>| match slot {
                Some(id) => self.cards[id.0 as usize].write_infos(
                    flags,
                    self.is_related_to_chains(id) || publics.contains(&id),
                    self.cards[id.0 as usize]
                        .reason_card
                        .map(|r| &self.cards[r.0 as usize]),
                    self.cards[id.0 as usize]
                        .equiping_target
                        .map(|t| &self.cards[t.0 as usize]),
                    types[&id],
                    props[&id],
                    stats.get(&id).copied(),
                    cannot.contains(&id),
                    effect_flags.get(&id).copied().unwrap_or(0),
                    &self.cards[id.0 as usize]
                        .target_cards
                        .iter()
                        .map(|t| &self.cards[t.0 as usize])
                        .collect::<Vec<_>>(),
                    &self.cards[id.0 as usize]
                        .xyz_materials
                        .iter()
                        .map(|t| self.cards[t.0 as usize].data.code)
                        .collect::<Vec<_>>(),
                    &mut body,
                ),
                None => {
                    body.i16(0);
                }
            };
            match loc {
                field::MZONE => pf.mzone.iter().for_each(|s| one(*s)),
                field::SZONE => pf.szone.iter().for_each(|s| one(*s)),
                _ => {
                    if let Some(list) = pf.list(loc) {
                        list.iter().for_each(|id| one(Some(*id)));
                    }
                }
            }
        }
        let body = body.finish();
        let mut out = Writer::new();
        out.u32(u32::try_from(body.len()).expect("query fits u32"))
            .bytes(&body);
        out.finish()
    }

    /// The whole-field summary. Upstream: `OCG_DuelQueryField`.
    #[must_use]
    pub fn query_field(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.write_field_info(&mut w);
        w.finish()
    }

    /// The body shared by `OCG_DuelQueryField` and `field::reload_field_info` (which prefixes `MSG_RELOAD_FIELD`).
    fn write_field_info(&self, w: &mut Writer) {
        // The C++ writes the 64-bit option word as 32 bits.
        #[allow(clippy::cast_possible_truncation)]
        w.u32(self.field.options as u32);
        for pf in &self.field.players {
            w.u32(pf.lp as u32);
            for slot in pf
                .mzone
                .iter()
                .map(|s| s.as_ref())
                .chain(pf.szone.iter().map(|s| s.as_ref()))
            {
                match slot {
                    Some(id) => {
                        // zone cards: present marker, position byte, overlay count
                        #[allow(clippy::cast_possible_truncation)]
                        w.u8(1)
                            .u8(self.cards[id.0 as usize].position as u8)
                            .u32(self.cards[id.0 as usize].xyz_materials.len() as u32);
                    }
                    None => {
                        w.u8(0);
                    }
                }
            }
            for n in [
                pf.main.len(),
                pf.hand.len(),
                pf.grave.len(),
                pf.removed.len(),
                pf.extra.len(),
            ] {
                w.u32(u32::try_from(n).expect("fits"));
            }
            w.u32(pf.extra_p_count);
        }
        w.u32(u32::try_from(self.core.chains.current_chain.len()).expect("fits"));
        for ch in &self.core.chains.current_chain {
            let d = &self.effects[ch.triggering_effect.0 as usize];
            // `get_handler()`: the Xyz monster for an Xyz-material effect
            let k = &self.cards[self
                .effect_get_handler(ch.triggering_effect)
                .expect("a chained effect has a handler")
                .0 as usize];
            w.u32(k.data.code);
            k.write_info_location(w);
            w.u8(ch.triggering_controler)
                .u8(ch.triggering_location as u8)
                .u32(ch.triggering_sequence)
                .u64(d.description);
        }
    }

    /// Upstream: `field::reload_field_info`: `MSG_RELOAD_FIELD` with the same body as `OCG_DuelQueryField`.
    pub(crate) fn reload_field_info(&mut self) {
        let mut w = Writer::new();
        w.u8(crate::types::constants::MSG_RELOAD_FIELD as u8);
        self.write_field_info(&mut w);
        self.send_msg(&w.finish());
    }

    /// Appends one framed message. Upstream: `duel::new_message` (the fork reports stat changes first and numbers the message).
    pub(crate) fn send_msg(&mut self, payload: &[u8]) {
        self.report_stat_changes();
        crate::wire::push_frame(&mut self.out, payload);
        self.msg_serial += 1;
    }

    /// The creation of a message whose body is written later (upstream creates it, then changes the duel, then fills it in): the
    /// stat changes are reported and the message numbered now; the frame is appended with the bare `processor::emit`.
    pub(crate) fn begin_msg(&mut self) {
        self.report_stat_changes();
        self.msg_serial += 1;
    }

    /// Installs (or removes) the stat-change handler. Fork extension: `OCG_DuelSetStatChangeHandler`.
    ///
    /// With a handler, the ATK/DEF of every Monster Zone card is compared with the last reported value each time a message is
    /// created and when [`Duel::process`] returns; the handler is called for each difference (players 0, 1; zones 0 to 6;
    /// ATK before DEF). A card's first observation in the zone is its baseline and is not reported. No duel state changes.
    pub fn set_stat_change_handler(&mut self, handler: Option<StatChangeHandler>) {
        self.stat_handler = handler;
    }

    /// Installs (or removes) the card state handler (fork extension, md A11: the md client's `CardUpdate` refresh, which
    /// reads the engine's state at the point the record is pushed).
    ///
    /// At the same points as the stat-change handler, each team's Monster and Spell & Trap Zones are queried with `flags` and
    /// reported when the bytes differ from the last report (the first report of each is unconditional). No duel state changes.
    pub fn set_card_state_handler(&mut self, flags: u32, handler: Option<CardStateHandler>) {
        self.state_hook = handler.map(|handler| CardStateHook {
            flags,
            handler,
            seen: Default::default(),
        });
    }

    /// The card state half of [`Self::report_stat_changes`].
    fn report_card_states(&mut self) {
        let Some(mut hook) = self.state_hook.take() else {
            return;
        };
        for team in 0..2u8 {
            for (i, location) in [c::LOCATION_MZONE, c::LOCATION_SZONE]
                .into_iter()
                .enumerate()
            {
                #[allow(clippy::cast_possible_truncation)]
                let location = location as u32;
                let data = self.query_location(team, location, hook.flags);
                let seen = &mut hook.seen[usize::from(team)][i];
                if *seen != data {
                    seen.clone_from(&data);
                    (hook.handler)(&CardState {
                        msg_serial: self.msg_serial,
                        team,
                        location,
                        data,
                    });
                }
            }
        }
        self.state_hook = Some(hook);
    }

    /// The effects on the players (fork extension), in the order they were registered, one entry per card, owner and
    /// affected player: those registered on the duel that are still to reset (`Duel.RegisterEffect`, lingering
    /// effects) and the cards' own player-targeted effects. It only reads.
    ///
    /// An effect affects the players its target ranges name; one with no player target reaches the sides whose
    /// locations it ranges over. Duel effects without a reset (scripts' global checks) are not listed.
    pub fn query_player_effects(&mut self) -> Vec<PlayerEffect> {
        let fe = &self.field.effects;
        let mut ids: Vec<crate::ids::EffectId> = fe
            .aura
            .0
            .iter()
            .chain(&fe.continuous.0)
            .map(|x| x.1)
            .collect();
        ids.sort_by_key(|e| self.effects[e.0 as usize].id);
        let mut out: Vec<PlayerEffect> = Vec::new();
        for e in ids {
            let d = &self.effects[e.0 as usize];
            let lingering = d.flag[0] & crate::effects::FLAG_FIELD_ONLY != 0;
            let targeted = d.flag[0] & crate::effects::FLAG_PLAYER_TARGET != 0;
            if !(lingering && d.reset_flag != 0 || targeted) {
                continue;
            }
            let (Some(card), s, o) = (d.handler, d.s_range, d.o_range) else {
                continue;
            };
            if !self.effect_is_available(e) {
                continue;
            }
            let owner = self.effect_handler_player(e) & 1;
            let code = self.cards[card.0 as usize].data.code;
            if code == 0 {
                continue; // an effect of the scripts' own, on no card
            }
            for player in 0..2u8 {
                let hit = if targeted {
                    self.effect_is_target_player(e, player)
                } else if player == owner {
                    s != 0
                } else {
                    o != 0
                };
                let entry = PlayerEffect {
                    code,
                    owner,
                    affects: player,
                };
                if hit && !out.contains(&entry) {
                    out.push(entry);
                }
            }
        }
        out
    }

    /// Upstream (fork): `duel::report_stat_changes`.
    pub(crate) fn report_stat_changes(&mut self) {
        if (self.stat_handler.is_none() && self.state_hook.is_none()) || self.in_stat_report {
            return;
        }
        self.in_stat_report = true; // get_attack() may run Lua that creates messages
        let mut changes = Vec::new();
        let players = if self.stat_handler.is_some() { 2 } else { 0 };
        for p in 0..players {
            for seq in 0..self.field.players[p].mzone.len() {
                let Some(id) = self.field.players[p].mzone[seq] else {
                    continue;
                };
                if self.cards[id.0 as usize].location != field::MZONE {
                    continue;
                }
                let now = [self.card_get_attack(id), self.card_get_defense(id)];
                for (i, kind) in [StatKind::Attack, StatKind::Defense]
                    .into_iter()
                    .enumerate()
                {
                    let seen = &mut self.cards[id.0 as usize].stat_reported[i];
                    let old = std::mem::replace(seen, now[i]);
                    if old != crate::card::STAT_UNSEEN && old != now[i] {
                        changes.push(StatChange {
                            msg_serial: self.msg_serial,
                            controller: p as u8,
                            location: c::LOCATION_MZONE as u32,
                            sequence: seq as u32,
                            code: self.cards[id.0 as usize].data.code,
                            kind,
                            old_value: old,
                            new_value: now[i],
                        });
                    }
                }
            }
        }
        if let Some(handler) = self.stat_handler.as_mut() {
            for change in &changes {
                handler(change);
            }
        }
        self.report_card_states();
        self.in_stat_report = false;
    }

    /// Advances the engine until it has messages for the host or needs an answer.
    ///
    /// # Errors
    /// [`DuelError::Unsupported`], and from then on every call.
    pub(crate) fn advance_inner(&mut self) -> Result<Step, DuelError> {
        self.started = true;
        if let Some(player) = self.pending_prompt.take() {
            return Ok(Step::Awaiting(player));
        }
        let status = self.process_inner()?;
        let bytes = self.drain_output();
        let messages: Vec<Message> = crate::wire::frames(&bytes)
            .expect("the core frames its own output")
            .into_iter()
            .map(|f| Message::decode(f).expect("the core emits well-formed messages"))
            .collect();
        Ok(match status {
            crate::processor::Status::End if messages.is_empty() => Step::Finished,
            crate::processor::Status::Awaiting => {
                let player = self.awaited_player().expect("a prompt unit is waiting");
                if messages.is_empty() {
                    Step::Awaiting(player)
                } else {
                    self.pending_prompt = Some(player);
                    Step::Messages(messages)
                }
            }
            _ => Step::Messages(messages),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn card_data(&mut self, _: u32) -> Option<CardData> {
            None
        }
        fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
            None
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn the_duel_owns_an_interpreter_that_runs_loaded_scripts() {
        let mut d = Duel::builder(NoHost).seed([1, 2, 3, 4]).build().unwrap();
        assert!(d.load_script("=constant", b"X = 40 + 2"));
        assert_eq!(d.script_global_integer("X"), Some(42));
        assert!(!d.load_script("=bad", b"error('no')"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn debug_message_reaches_the_host_log() {
        struct Logging(std::rc::Rc<std::cell::RefCell<Vec<String>>>);
        impl Host for Logging {
            fn card_data(&mut self, _: u32) -> Option<CardData> {
                None
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
            fn log(&mut self, kind: LogKind, m: &str) {
                self.0.borrow_mut().push(format!("{kind:?}:{m}"));
            }
        }
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut d = Duel::builder(Logging(log.clone()))
            .seed([1, 2, 3, 4])
            .build()
            .unwrap();
        assert!(d.load_script("=t", b"Debug.Message('a', 7, nil, true, 1.5)"));
        assert!(!d.load_script("=e", b"error('boom')"));
        let got = log.borrow().clone();
        assert_eq!(
            &got[..5],
            [
                "FromScript:a",
                "FromScript:7",
                "FromScript:nil",
                "FromScript:true",
                "FromScript:1.5"
            ]
        );
        assert!(got[5].starts_with("Error:") && got[5].contains("boom"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn groups_are_created_counted_and_cloned_from_scripts() {
        let card = |seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: seq,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card(0))
            .card(card(1))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let src = b"g = Group.CreateGroup(c0, nil, c1, c0); n = g:GetCount(); h = g:Clone(); m = h:GetCount(); k = g:KeepAlive() == g and 1 or 0";
        assert!(d.load_script("=t", src));
        assert_eq!(
            [
                d.script_global_integer("n"),
                d.script_global_integer("m"),
                d.script_global_integer("k")
            ],
            [Some(2), Some(2), Some(1)]
        );
        assert!(!d.load_script("=e", b"Group.CreateGroup(5)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn groups_collected_by_lua_are_freed() {
        let mut d = Duel::builder(NoHost).seed([1, 2, 3, 4]).build().unwrap();
        assert!(d.load_script("=keep", b"kept = Group.CreateGroup()"));
        for _ in 0..10 {
            assert!(d.load_script("=t", b"for _ = 1, 1000 do Group.CreateGroup() end"));
            d.lua_mut().collect(true);
            assert!(d.load_script("=t", b""));
        }
        assert!(
            d.groups.len() < 100,
            "{} groups are stored, 1 is reachable",
            d.groups.len()
        );
        assert!(d.load_script("=t", b"n = kept:GetCount()"));
        assert_eq!(d.script_global_integer("n"), Some(0));
        // `process` frees them too
        assert!(d.load_script("=t", b"for _ = 1, 1000 do Group.CreateGroup() end"));
        d.lua_mut().collect(true);
        d.start();
        d.process();
        assert!(d.groups.len() < 100, "{} groups are stored", d.groups.len());
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_card_can_start_in_a_location_without_a_list() {
        // Upstream `OCG_DuelNewCard` has no location whitelist: `is_location_useable` accepts
        // `LOCATION_OVERLAY` and 0, and `field::add_card` leaves the card in no zone list.
        let card = |location| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 4001,
            location,
            sequence: 0,
            position: Position::FACEUP_ATTACK,
        };
        let d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card(Location::OVERLAY))
            .card(card(Location::empty()))
            .build()
            .unwrap();
        assert_eq!(d.cards.len(), 2);
        for (i, loc) in [(0usize, 0x80u8), (1, 0)] {
            let c = &d.cards[i];
            assert_eq!(c.location, loc);
            assert_eq!(c.controller, Some(Player::One));
            assert_eq!(c.position, u32::from(Position::FACEUP_ATTACK.bits()));
        }
        let pf = &d.field.players[0];
        assert!(
            pf.main.is_empty()
                && pf.hand.is_empty()
                && pf.grave.is_empty()
                && pf.removed.is_empty()
                && pf.extra.is_empty()
                && pf.mzone.iter().all(Option::is_none)
                && pf.szone.iter().all(Option::is_none)
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_card_given_as_fusion_material_reaches_the_condition_as_a_group() {
        let card = |code| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: Location::HAND,
            sequence: 0,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card(1))
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        // enough calls that some collection cycles end between the creation of the two groups
        assert!(d.load_script(
            "=t",
            b"e = Effect.CreateEffect(c0); e:SetType(1); e:SetCode(230)
            e:SetCondition(function(e, g, forced) total = total + 1; if g and forced then both = both + 1 end return true end)
            c0:RegisterEffect(e)
            total, both = 0, 0
            for _ = 1, 50000 do c0:CheckFusionMaterial(c0, c0) end"
        ));
        assert_eq!(
            (
                d.script_global_integer("total"),
                d.script_global_integer("both")
            ),
            (Some(50000), Some(50000))
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effect_setters_and_getters_follow_the_c_rules() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c", &h);
        let src = b"e = Effect.CreateEffect(c); e:SetType(EFFECT_TYPE_ACTIVATE); t = e:GetType(); r = e:GetRange()
            e:SetRange(0x800|0x1000); r2 = e:GetRange(); e:SetProperty(0xff, 5); p = e:GetProperty()
            e:SetCode(1002); k = e:GetCode(); e:SetAbsoluteRange(1, 3, 4); tr = e:GetTargetRange(); same = e:GetOwner() == c and 1 or 0";
        d.load_script("=consts", b"EFFECT_TYPE_ACTIVATE = 0x10");
        assert!(d.load_script("=t", src));
        let g = |d: &mut Duel, n: &str| d.script_global_integer(n);
        assert_eq!(g(&mut d, "t"), Some(0x10 | 0x8 | 0x2)); // ACTIONS and FIELD are implied
        assert_eq!(g(&mut d, "r"), Some(0x08 + 0x100 + 0x02));
        assert_eq!(g(&mut d, "r2"), Some(0x04)); // MMZONE|EMZONE collapse into MZONE
        assert_eq!(g(&mut d, "p"), Some(0xb0)); // 0xff & !0x4f
        assert_eq!(
            (g(&mut d, "k"), g(&mut d, "tr"), g(&mut d, "same")),
            (Some(1002), Some(4), Some(1))
        );
        assert!(!d.load_script("=e", b"e = Effect.CreateEffect(c); e:SetCode()"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn function_and_value_fields_are_stored_like_the_c_core() {
        struct Logging(std::rc::Rc<std::cell::RefCell<Vec<String>>>);
        impl Host for Logging {
            fn card_data(&mut self, _: u32) -> Option<CardData> {
                None
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
            fn log(&mut self, _: LogKind, m: &str) {
                self.0.borrow_mut().push(m.to_owned());
            }
        }
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(Logging(log.clone()))
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c", &h);
        assert!(d.load_script("=t", b"e = Effect.CreateEffect(c); e:SetCondition(function() end); e:SetCost(print); e:SetOperation(nil); e:SetValue(7)"));
        let e = &d.effects[0];
        assert!(e.condition != 0 && e.cost != 0 && e.target == 0 && e.operation == 0);
        assert_eq!((e.value, e.flag[0] & 2), (7, 0));
        assert!(d.load_script("=t2", b"e:SetValue(true); e2 = Effect.CreateEffect(c); e2:SetValue(function() end); e:SetOwnerPlayer(5); e:SetOwnerPlayer(1)"));
        assert_eq!((d.effects[0].value, d.effects[0].effect_owner), (1, 1));
        assert!(d.effects[1].value != 0 && d.effects[1].flag[0] & 2 != 0);
        assert!(!d.load_script("=t3", b"e:SetCondition(nil)"));
        assert!(!d.load_script("=t4", b"e:SetValue()"));
        // a number outside 32 bits becomes a constant function, as upstream stores it
        assert!(d.load_script("=t5", b"e:SetValue(2^40)"));
        assert!(d.effects[0].flag[0] & 2 != 0);
        // (the first line is the missing `initial_effect` of this unscripted effect-typed card)
        let got: Vec<_> = log
            .borrow()
            .iter()
            .filter(|m| m.starts_with('t'))
            .cloned()
            .collect();
        assert_eq!(
            got[0],
            "t3:1: Parameter 2 should be \"Function\" but is \"nil\"."
        );
        assert_eq!(got[1], "t4:1: 2 Parameters are needed.");
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn labels_take_a_table_or_the_stack() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c", &h);
        let src = b"e = Effect.CreateEffect(c); z = e:GetLabel(); e:SetLabel(3, 4, 5); a, b, k = e:GetLabel()
            e:SetLabel({10, 20}); x, y, w = e:GetLabel(); e:SetLabel(7); only = select('#', e:GetLabel())";
        assert!(d.load_script("=t", src));
        let g = |d: &mut Duel, n: &str| d.script_global_integer(n);
        assert_eq!(
            [
                g(&mut d, "z"),
                g(&mut d, "a"),
                g(&mut d, "b"),
                g(&mut d, "k")
            ],
            [Some(0), Some(3), Some(4), Some(5)]
        );
        assert_eq!(
            [g(&mut d, "x"), g(&mut d, "y"), g(&mut d, "only")],
            [Some(10), Some(20), Some(1)]
        );
        assert_eq!(d.effects[0].label, [7]);
        assert!(!d.load_script("=e", b"e:SetLabel('x')"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn group_mutation_iteration_and_operators() {
        let card = |seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: seq,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card(0))
            .card(card(1))
            .card(card(2))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let src = b"g = Group.CreateGroup(c2); g:AddCard(c0); g:Merge(Group.FromCards(c1))
            n = 0; first = g:GetFirst() == c0 and 1 or 0
            local c = g:GetFirst(); while c do n = n + 1; c = g:GetNext() end
            at1 = g:TakeatPos(1) == c1 and 1 or 0; none = g:TakeatPos(3) == nil and 1 or 0
            has = g:IsContains(c1) and 1 or 0; len = #g
            h = g - c1; hl = h:GetCount(); gl = g:GetCount()
            g:RemoveCard(c0); rl = g:GetCount(); eq = (g:Equal(Group.CreateGroup(c1, c2))) and 1 or 0
            lt = (h < Group.CreateGroup(c0, c1, c2)) and 1 or 0";
        assert!(d.load_script("=t", src));
        let g = |d: &mut Duel, n: &str| d.script_global_integer(n);
        let names = [
            "n", "first", "at1", "none", "has", "len", "hl", "gl", "rl", "eq", "lt",
        ];
        let got: Vec<_> = names.iter().map(|n| g(&mut d, n)).collect();
        assert_eq!(got, [3, 1, 1, 1, 1, 3, 2, 3, 2, 1, 1].map(Some));
        assert!(!d.load_script("=e", b"x = Group.CreateGroup(c0); x:GetNext()"));
        assert!(!d.load_script("=e2", b"x:RemoveCard(x)"));
        assert!(!d.load_script("=e3", b"x:AddCard(nil)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn card_getters_report_the_state_the_core_holds() {
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    alias: if code == 1005 { 1000 } else { 0 },
                    card_type: 0x21,
                    level: 4,
                    attribute: 0x10,
                    race: 0x20,
                    attack: 1800,
                    defense: -2,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
        }
        let place = |code, loc: Location, seq| NewCard {
            team: Player::Two,
            duelist: 0,
            controller: Player::Two,
            code,
            location: loc,
            sequence: seq,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .card(place(1005, Location::MZONE, 1))
            .card(place(2000, Location::HAND, 0))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let src = b"code = c0:GetCode(); orig = c0:GetOriginalCode(); typ = c0:GetType(); lv = c0:GetLevel()
            atk = c0:GetAttack(); def_m = c0:GetDefense(); def_h = c1:GetDefense(); own = c0:GetOwner(); ctl = c0:GetControler()
            loc = c0:GetLocation(); seq = c0:GetSequence(); pos = c0:GetPosition(); loc_h = c1:GetLocation(); rk = c0:GetRank(); fid0 = c0:GetFieldID(); fid1 = c1:GetRealFieldID()";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = [
            "code", "orig", "typ", "lv", "atk", "def_m", "def_h", "own", "ctl", "loc", "seq",
            "pos", "loc_h", "rk", "fid0", "fid1",
        ]
        .iter()
        .map(|n| d.script_global_integer(n))
        .collect();
        assert_eq!(
            got,
            [1000, 1000, 0x21, 4, 1800, 0, 0, 1, 1, 4, 1, 1, 2, 0, 1, 2].map(Some)
        );
        assert!(d.load_script("=e", b"c0:GetCode(c1)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn original_and_base_getters() {
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: if code == 1 { 0x800001 } else { 0x21 },
                    level: 4,
                    attribute: 0x10,
                    race: 0x20,
                    attack: 1800,
                    defense: -2,
                    left_scale: 3,
                    right_scale: 5,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
        }
        let place = |code| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: Location::HAND,
            sequence: 0,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .card(place(1))
            .card(place(2))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let src = b"oa = c1:GetOriginalAttribute(); orc = c1:GetOriginalRace(); ol = c1:GetOriginalLevel(); olx = c0:GetOriginalLevel()
            orank = c0:GetOriginalRank(); orank_n = c1:GetOriginalRank(); ls = c1:GetOriginalLeftScale(); rs = c1:GetOriginalRightScale()
            ba = c1:GetBaseAttack(); bd = c1:GetBaseDefense(); lk = c0:GetLink(); lk_n = c1:GetLink()";
        assert!(d.load_script("=t", src));
        let names = [
            "oa", "orc", "ol", "olx", "orank", "orank_n", "ls", "rs", "ba", "bd", "lk", "lk_n",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(got, [0x10, 0x20, 4, 0, 4, 0, 3, 5, 1800, 0, 0, 0].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn card_property_predicates() {
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: 0x21,
                    level: 4,
                    attribute: 0x10,
                    race: 0x20,
                    attack: 1800,
                    defense: 1000,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
        }
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 77,
            location: Location::HAND,
            sequence: 0,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"local function b(x) return x and 1 or 0 end
            code1 = b(c0:IsCode(1, 77)); code2 = b(c0:IsCode({5, 6}, nil)); code3 = b(c0:IsCode(5, nil, 77))
            lv1 = b(c0:IsLevel(4)); lv2 = b(c0:IsLevel(3, 5)); rk = b(c0:IsRank(4))
            atk1 = b(c0:IsAttack(1800)); atk2 = b(c0:IsAttack(1000)); df = b(c0:IsDefense(1000))
            ty1 = b(c0:IsType(0x1)); ty2 = b(c0:IsType(0x2)); ra = b(c0:IsRace(0x20)); at = b(c0:IsAttribute(0x20))
            oc = b(c0:IsOriginalCode(77)); ot = b(c0:IsOriginalType(0x20)); orc = b(c0:IsOriginalRace(0x20)); oat = b(c0:IsOriginalAttribute(0x10))";
        assert!(d.load_script("=t", src));
        let names = [
            "code1", "code2", "code3", "lv1", "lv2", "rk", "atk1", "atk2", "df", "ty1", "ty2",
            "ra", "at", "oc", "ot", "orc", "oat",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(
            got,
            [1, 0, 1, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 1, 1, 1, 1].map(Some)
        );
        assert!(d.load_script("=e", b"c0:IsType(1, c0, 0)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn duel_library_reads_the_field() {
        let at = |controller, loc: Location, seq| NewCard {
            team: controller,
            duelist: 0,
            controller,
            code: 1,
            location: loc,
            sequence: seq,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(at(Player::One, Location::MZONE, 0))
            .card(at(Player::One, Location::MZONE, 5))
            .card(at(Player::One, Location::HAND, 0))
            .card(at(Player::Two, Location::GRAVE, 0))
            .card(at(Player::Two, Location::DECK, 0))
            .card(at(Player::One, Location::SZONE, 5))
            .build()
            .unwrap();
        let src = b"lp = Duel.GetLP(0); lp_bad = Duel.GetLP(2) == nil and 1 or 0
            Duel.SetLP(1, -50); lp1 = Duel.GetLP(1)
            tp = Duel.GetTurnPlayer(); mp = Duel.IsMainPhase() and 1 or 0
            mz = Duel.GetFieldGroupCount(0, 0x4, 0); mz_both = Duel.GetFieldGroupCount(0, 0x4, 0x4)
            emz = Duel.GetFieldGroupCount(0, 0x1000, 0); mmz = Duel.GetFieldGroupCount(0, 0x800, 0)
            hand = Duel.GetFieldGroupCount(0, 0x2, 0); opp = Duel.GetFieldGroupCount(0, 0, 0x11)
            fz = Duel.GetFieldGroupCount(0, 0x100, 0); g = Duel.GetFieldGroup(0, 0xff, 0xff):GetCount()";
        assert!(d.load_script("=t", src));
        let names = [
            "lp_bad", "lp1", "tp", "mp", "mz", "mz_both", "emz", "mmz", "hand", "opp", "fz", "g",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(got, [1, 0, 0, 0, 2, 2, 1, 1, 1, 2, 1, 6].map(Some));
        assert_eq!(d.script_global_integer("lp"), Some(8000));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effects_register_on_cards_and_the_field() {
        let place = |code, loc: Location, seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: loc,
            sequence: seq,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(place(1, Location::MZONE, 0))
            .card(place(2, Location::HAND, 0))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let ids_before = d.field.field_id;
        let src = b"e1 = Effect.CreateEffect(c0); e1:SetType(1); e1:SetCode(100); r1 = c0:RegisterEffect(e1)
            r1b = c0:RegisterEffect(e1)
            e2 = Effect.CreateEffect(c0); e2:SetType(0x2); e2:SetCode(200); e2:SetRange(0x4); r2 = c0:RegisterEffect(e2)
            e3 = Effect.CreateEffect(c1); e3:SetType(0x2); e3:SetCode(201); e3:SetRange(0x4); r3 = c1:RegisterEffect(e3)
            e4 = Effect.CreateEffect(c0); e4:SetType(1); e4:SetCode(100); r4 = c0:RegisterEffect(e4)";
        assert!(d.load_script("=t", src));
        let g = |d: &mut Duel, n: &str| d.script_global_integer(n);
        assert_eq!(
            [
                g(&mut d, "r1"),
                g(&mut d, "r1b"),
                g(&mut d, "r2"),
                g(&mut d, "r3"),
                g(&mut d, "r4")
            ],
            [
                i64::from(ids_before),
                -1,
                i64::from(ids_before) + 1,
                i64::from(ids_before) + 2,
                i64::from(ids_before) + 3
            ]
            .map(Some)
        );
        // single effects: both code-100 effects in insertion order; the field effect is in the aura container
        let singles: Vec<_> = d.cards[0]
            .effects
            .single
            .0
            .iter()
            .map(|&(k, e)| (k, e.0))
            .collect();
        assert_eq!(singles, [(100, 0), (100, 3)]);
        // e2's range includes the monster zone and its card is there; e3's card is in hand
        assert_eq!(d.field.effects.aura.0.len(), 1);
        assert_eq!(d.field.effects.aura.0[0], (200, crate::ids::EffectId(1)));
        assert_eq!(d.effects[0].handler, Some(CardId(0)));
        assert!(d.load_script("=e", b"e5 = Effect.CreateEffect(c0); e5:SetType(1); e5:SetProperty(0x80000); c0:RegisterEffect(e5)"));
        assert_eq!(d.field.effects.oath.len(), 1);
        // a client hint is registered and announced
        assert!(d.load_script("=e", b"e6 = Effect.CreateEffect(c0); e6:SetType(1); e6:SetProperty(0x4000000); c0:RegisterEffect(e6)"));
        assert!(d
            .out
            .iter()
            .any(|&b| b == crate::types::constants::MSG_CARD_HINT as u8));
        // a copy-inheriting effect registers (it inherits only from a reason effect with a copy id)
        assert!(d.load_script("=e", b"e7 = Effect.CreateEffect(c0); e7:SetType(1); e7:SetProperty(0x2000); c0:RegisterEffect(e7)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn field_effects_follow_the_card_between_locations() {
        let place = |code, loc: Location, seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: loc,
            sequence: seq,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(place(1, Location::HAND, 0))
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        // a field effect that is active in the monster zone, and a single-range effect
        assert!(d.load_script("=t", b"e = Effect.CreateEffect(c0); e:SetType(2); e:SetCode(200); e:SetRange(0x4); c0:RegisterEffect(e)"));
        assert!(
            d.field.effects.aura.is_empty(),
            "the card is in hand: out of range"
        );
        let id = CardId(0);
        assert!(d.place_card_for_test(id));
        assert_eq!(
            d.field.effects.aura.0.len(),
            1,
            "entering the monster zone applies it"
        );
        let before = d.effects[0].id;
        d.card_enable_field_effect(id, false);
        let counter = d.field.field_id;
        d.card_enable_field_effect(id, true);
        assert_eq!(
            d.effects[0].id, counter,
            "enabling renumbers in-range effects from the shared counter"
        );
        assert!(d.effects[0].id > before);
        d.unplace_card(id);
        assert!(
            d.field.effects.aura.is_empty(),
            "leaving the field cancels it"
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn scripted_cards_run_initial_effect_while_the_duel_is_built() {
        struct Scripts(std::rc::Rc<std::cell::RefCell<Vec<String>>>);
        impl Host for Scripts {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                // 0x21: normal monster-ish type bits (TYPE_MONSTER | TYPE_NORMAL is 0x11; 0x21 adds effect)
                Some(CardData {
                    code,
                    card_type: if code == 3000 { 0x11 } else { 0x21 },
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
                match name {
                    "c1000.lua" => Some(Cow::Borrowed(
                        b"local s = c1000\nfunction s.initial_effect(c)\n local e = Effect.CreateEffect(c)\n e:SetType(1)\n e:SetCode(330)\n c:RegisterEffect(e)\n Debug.Message(c:GetCode())\nend" as &[u8],
                    )),
                    "c2000.lua" => Some(Cow::Borrowed(b"x = 1\nfunction c2000.initial_effect(c) error('broken') end" as &[u8])),
                    _ => None,
                }
            }
            fn log(&mut self, kind: LogKind, m: &str) {
                self.0.borrow_mut().push(format!("{kind:?}:{m}"));
            }
        }
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let place = |code, seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: Location::DECK,
            sequence: seq,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(Scripts(log.clone()))
            .seed([1, 2, 3, 4])
            .card(place(1000, 0))
            .card(place(2000, 1))
            .card(place(3000, 2))
            .card(place(4000, 3))
            .build()
            .unwrap();
        // the effect monster with a script registered one single effect, flagged as initial
        assert_eq!(d.effects.len(), 1);
        assert_eq!(d.effects[0].handler, Some(CardId(0)));
        assert_ne!(
            d.effects[0].flag[0] & 1,
            0,
            "registered during initial_effect"
        );
        assert_eq!(
            d.cards[0].status & u32::try_from(c::STATUS_INITIALIZING).unwrap(),
            0
        );
        let got = log.borrow().clone();
        assert_eq!(got[0], "FromScript:1000");
        assert!(got[1].contains("stack traceback"), "{got:?}");
        assert!(got[2].contains("broken"), "{got:?}");
        // c4000 has no script but is an effect monster: the missing initial_effect is reported
        assert!(got[3].contains("c4000.initial_effect"), "{got:?}");
        assert_eq!(
            got.len(),
            4,
            "the normal monster 3000 has no script and logs nothing: {got:?}"
        );
        // a duel with registered effects must not be processed by the effect-free processor
        d.start();
        let panicked =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.process())).is_err();
        assert!(panicked);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effect_values_call_the_script_function_with_card_effect_and_extra_args() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        assert!(d.load_script("=t", b"plain = Effect.CreateEffect(c0); plain:SetValue(300)
            fn = Effect.CreateEffect(c0); fn:SetValue(function(e, c, x) if e == fn and c == c0 then return x * 2, 9 end return -1 end)
            bad = Effect.CreateEffect(c0); bad:SetValue(function() error('nope') end)"));
        use crate::ids::EffectId;
        assert_eq!(d.effect_get_value(EffectId(0), Some(CardId(0)), &[]), 300);
        assert_eq!(d.effect_get_value(EffectId(1), Some(CardId(0)), &[21]), 42);
        assert_eq!(
            d.effect_get_values(EffectId(1), Some(CardId(0)), &[4]),
            [8, 9]
        );
        assert_eq!(
            d.effect_get_value(EffectId(1), None, &[4]),
            -1,
            "the effect-less overload passes no card"
        );
        assert_eq!(
            d.effect_get_value(EffectId(2), Some(CardId(0)), &[]),
            0,
            "a failing function reads as 0"
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn filter_effect_applies_availability_range_condition_and_target_rules() {
        let place = |code, loc: Location, seq, pos| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: loc,
            sequence: seq,
            position: pos,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(place(1, Location::MZONE, 0, Position::FACEUP_ATTACK))
            .card(place(2, Location::MZONE, 1, Position::FACEDOWN_DEFENSE))
            .card(place(3, Location::HAND, 0, Position::FACEDOWN))
            .build()
            .unwrap();
        for (i, h) in d
            .cards
            .iter()
            .map(|c| c.lua.clone())
            .collect::<Vec<_>>()
            .iter()
            .enumerate()
        {
            d.lua_mut().set_global_object(&format!("c{i}"), h);
        }
        let src = b"
            -- a single effect with a condition that flips with a global
            ok = true
            s1 = Effect.CreateEffect(c0); s1:SetType(1); s1:SetCode(500); s1:SetCondition(function() return ok end); c0:RegisterEffect(s1)
            -- a single-range effect: only while c1 is in the monster zone and face-up
            s2 = Effect.CreateEffect(c1); s2:SetType(1); s2:SetCode(500); s2:SetProperty(0x20000); s2:SetRange(0x4); c1:RegisterEffect(s2)
            -- a field effect on c0 that targets monsters of its controller whose target function says yes
            f1 = Effect.CreateEffect(c0); f1:SetType(2); f1:SetCode(500); f1:SetRange(0x4); f1:SetTargetRange(0x4, 0)
            f1:SetTarget(function(e, c) return c == c0 end); c0:RegisterEffect(f1)
            r0 = {c0:IsHasEffect(500)}; n0 = #r0
            r1 = {c1:IsHasEffect(500)}; n1 = #r1
            ok = false
            r0b = {c0:IsHasEffect(500)}; n0b = #r0b
            r2 = c2:IsHasEffect(500)
            none = (c0:IsHasEffect(501) == nil) and 1 or 0";
        assert!(d.load_script("=t", src));
        let g = |d: &mut Duel, n: &str| d.script_global_integer(n);
        // c0 sees s1 (condition true) and f1 (targets it); c1 is face-down so its single-range effect is off
        assert_eq!(g(&mut d, "n0"), Some(2));
        assert_eq!(g(&mut d, "n1"), Some(0));
        // with the condition false only the field effect remains
        assert_eq!(g(&mut d, "n0b"), Some(1));
        assert_eq!(g(&mut d, "none"), Some(1));
        assert!(d.load_script("=u", b"x = (r2 == nil) and 1 or 0"));
        assert_eq!(g(&mut d, "x"), Some(1));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn label_objects_hold_objects_and_tables() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"e = Effect.CreateEffect(c0); none = (e:GetLabelObject() == nil) and 1 or 0
            e:SetLabelObject(c0); is_card = (e:GetLabelObject() == c0) and 1 or 0
            local t = {7}; e:SetLabelObject(t); is_tab = (e:GetLabelObject() == t) and 1 or 0
            e:SetLabelObject(nil); cleared = (e:GetLabelObject() == nil) and 1 or 0";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = ["none", "is_card", "is_tab", "cleared"]
            .iter()
            .map(|n| d.script_global_integer(n))
            .collect();
        assert_eq!(got, [1, 1, 1, 1].map(Some));
        assert!(!d.load_script("=e", b"e:SetLabelObject(5)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effect_query_functions() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::Two,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"e = Effect.CreateEffect(c0)
            e:SetCategory(0x30); e:SetProperty(0x10, 0x2); e:SetType(0x10); e:SetHintTiming(5, 6)
            cat = e:IsHasCategory(0x20) and 1 or 0; nocat = e:IsHasCategory(0x4) and 1 or 0
            p1 = e:IsHasProperty(0x10) and 1 or 0; p2 = e:IsHasProperty(0x10, 0x2) and 1 or 0
            p3 = e:IsHasProperty(0x10, 0x4) and 1 or 0; ty = e:IsHasType(0x10) and 1 or 0
            gc = e:GetCategory(); h1, h2 = e:GetHintTiming()
            own = (e:GetHandler() == nil) and 1 or 0; op = e:GetOwnerPlayer(); hp = e:GetHandlerPlayer()";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = [
            "cat", "nocat", "p1", "p2", "p3", "ty", "gc", "h1", "h2", "own",
        ]
        .iter()
        .map(|n| d.script_global_integer(n))
        .collect();
        assert_eq!(got, [1, 0, 1, 1, 0, 1, 0x30, 5, 6, 1].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effect_function_getters_return_what_was_set() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"e = Effect.CreateEffect(c0)
            none = (e:GetCondition() == nil and e:GetOperation() == nil) and 1 or 0
            local f = function() return true end
            e:SetCondition(f); e:SetOperation(f)
            same = (e:GetCondition() == f and e:GetOperation() == f) and 1 or 0
            e:SetValue(7); v = e:GetValue()
            e:SetProperty(0x2); e:SetValue(f); vf = (e:GetValue() == f) and 1 or 0";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = ["none", "same", "v", "vf"]
            .iter()
            .map(|n| d.script_global_integer(n))
            .collect();
        assert_eq!(got, [1, 1, 7, 1].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn effect_clone_copies_fields_and_owns_its_function_refs() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"e = Effect.CreateEffect(c0); e:SetCode(42); e:SetLabel(9)
            local f = function() return 1 end; e:SetCondition(f)
            c = e:Clone(); c:SetCode(43)
            diff = (c ~= e) and 1 or 0; k = c:GetCode(); o = e:GetCode(); l = c:GetLabel()
            same = (c:GetCondition() == f) and 1 or 0; h = (c:GetHandler() == nil) and 1 or 0";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = ["diff", "k", "o", "l", "same", "h"]
            .iter()
            .map(|n| d.script_global_integer(n))
            .collect();
        assert_eq!(got, [1, 43, 42, 9, 1, 1].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn count_limit_and_reset_are_stored() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"e = Effect.CreateEffect(c0)
            e:SetCountLimit(2, {1234, 3}, 8)
            a, b, c, f, i = e:GetCountLimit()
            e:SetReset(0x40000000); r, n = e:GetReset()
            p = e:GetProperty()";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = ["a", "b", "c", "f", "i", "r", "n", "p"]
            .iter()
            .map(|n| d.script_global_integer(n))
            .collect();
        assert_eq!(got, [2, 2, 1234, 8, 3, 0x7000_0000, 1, 4].map(Some));
        assert!(!d.load_script("=e", b"e:SetCountLimit(0)"));
        assert!(!d.load_script("=e", b"e:SetCountLimit(1, 0, 2)"));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn group_filters_clear_and_includes() {
        let mk = |seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: seq,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(mk(0))
            .card(mk(1))
            .card(mk(2))
            .build()
            .unwrap();
        for i in 0..3 {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object(&format!("c{i}"), &h);
        }
        let src = b"g = Group.FromCards(c0, c1, c2)
            local function is(c, want) return c == want end
            f1 = g:Filter(is, nil, c1):GetCount()
            f2 = g:FilterCount(function(c) return c ~= c0 end, nil)
            f3 = g:FilterCount(function(c) return true end, c2)
            ex1 = g:IsExists(is, 1, nil, c2) and 1 or 0
            ex2 = g:IsExists(is, 2, nil, c2) and 1 or 0
            ex3 = g:IsExists(is, 1, c2, c2) and 1 or 0
            inc1 = g:Includes(Group.FromCards(c0, c1)) and 1 or 0
            inc2 = Group.FromCards(c0):Includes(g) and 1 or 0
            bad = g:Filter(function(c) error('boom') end, nil):GetCount()
            g:Clear(); cleared = g:GetCount()";
        assert!(d.load_script("=t", src));
        let names = [
            "f1", "f2", "f3", "ex1", "ex2", "ex3", "inc1", "inc2", "bad", "cleared",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(got, [1, 2, 2, 1, 0, 0, 1, 0, 0, 0].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn group_aggregates_split_and_in_place_filters() {
        let mk = |seq| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location: Location::DECK,
            sequence: seq,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(mk(0))
            .card(mk(1))
            .card(mk(2))
            .build()
            .unwrap();
        for i in 0..3 {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object(&format!("c{i}"), &h);
        }
        let src = b"g = Group.FromCards(c0, c1, c2)
            local val = {[c0] = 4, [c1] = 1, [c2] = 4}
            local function v(c, add) return val[c] + (add or 0) end
            sum = g:GetSum(v, 10); orv = g:GetBitwiseOr(v); andv = g:GetBitwiseAnd(v)
            mg, mn = g:GetMinGroup(v); xg, xn = g:GetMaxGroup(v)
            minc = mg:GetCount(); maxc = xg:GetCount()
            yes, no = g:Split(function(c) return c ~= c1 end, c2)
            sy = yes:GetCount(); sn = no:GetCount()
            found = (g:SearchCard(function(c) return c == c1 end) == c1) and 1 or 0
            nof = (g:SearchCard(function(c) return false end) == nil) and 1 or 0
            local h = g:Clone():Match(function(c) return c ~= c0 end, nil); hm = h:GetCount()
            local r = g:Clone():Remove(function(c) return true end, c1); rm = r:GetCount()";
        assert!(d.load_script("=t", src));
        let names = [
            "sum", "orv", "andv", "mn", "xn", "minc", "maxc", "sy", "sn", "found", "nof", "hm",
            "rm",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(got, [39, 5, 0, 1, 4, 1, 2, 1, 2, 1, 1, 2, 1].map(Some));
        // an exception that is not in the group still lands in Split's second group, and blocks
        // the merge-walk of Match/Remove for exceptions after it
        let src = b"g = Group.FromCards(c1, c2); outside = Group.FromCards(c0, c2)
            y, n = g:Split(function(c) return true end, outside); split_n = n:GetCount(); split_y = y:GetCount()
            local r = g:Clone():Remove(function(c) return true end, outside); rm_after = r:GetCount()
            local m = g:Clone():Match(function(c) return true end, outside); m_after = m:GetCount()";
        assert!(d.load_script("=t", src));
        let got: Vec<_> = ["split_n", "split_y", "rm_after", "m_after"]
            .iter()
            .map(|n| d.script_global_integer(n))
            .collect();
        assert_eq!(got, [2, 1, 0, 2].map(Some));
    }

    /// `c0`, a monster that destroys itself once `gone` is set, is equipped with `c1`, a union-like card that is destroyed
    /// in its place. `setup` runs at the start of the duel. Returns the duel at the first idle prompt and the
    /// number of times `c0`'s self-destroy condition held (the script stops it at 200, so a loop ends).
    fn self_destroy_with_a_substitute(setup: &str) -> (Duel, i64) {
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: (c::TYPE_MONSTER | c::TYPE_NORMAL) as u32,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
        }
        let place = |location, sequence| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location,
            sequence,
            position: Position::FACEUP_ATTACK,
        };
        let config = PlayerConfig {
            life_points: 8000,
            starting_draw: 0,
            draw_per_turn: 0,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .player(Player::One, config)
            .player(Player::Two, config)
            .card(place(Location::MZONE, 0))
            .card(place(Location::MZONE, 1))
            .build()
            .unwrap();
        for i in 0..2 {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object(&format!("c{i}"), &h);
        }
        let src = format!(
            "gone, checks = false, 0
             local e = Effect.CreateEffect(c0); e:SetType({single}); e:SetCode({self_destroy})
             e:SetCondition(function()
                 if not gone or checks >= 200 then return false end
                 checks = checks + 1
                 return true
             end)
             c0:RegisterEffect(e)
             e = Effect.CreateEffect(c1); e:SetType({single}); e:SetCode({limit}); e:SetValue(1)
             c1:RegisterEffect(e)
             e = Effect.CreateEffect(c1); e:SetType({equip}); e:SetCode({substitute}); e:SetValue(1)
             c1:RegisterEffect(e)
             e = Effect.GlobalEffect(); e:SetType({continuous}); e:SetCode({startup})
             e:SetOperation(function() {setup} end)
             Duel.RegisterEffect(e, 0)",
            single = c::EFFECT_TYPE_SINGLE,
            self_destroy = c::EFFECT_SELF_DESTROY,
            limit = c::EFFECT_EQUIP_LIMIT,
            equip = c::EFFECT_TYPE_EQUIP,
            substitute = c::EFFECT_DESTROY_SUBSTITUTE,
            continuous = c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
            startup = c::EVENT_STARTUP,
        );
        assert!(d.load_script("=t", src.as_bytes()));
        d.start();
        for _ in 0..1000 {
            let status = d.process();
            let messages = d.take_messages();
            let asked = crate::wire::frames(&messages).unwrap().last().map(|m| m[0]);
            match status {
                crate::Status::Continue => {}
                // `Duel.Equip` asks for a Spell & Trap Zone
                crate::Status::Awaiting if asked == Some(c::MSG_SELECT_PLACE as u8) => {
                    d.respond(&[0, c::LOCATION_SZONE as u8, 0]);
                }
                _ => break,
            }
        }
        let checks = d.script_global_integer("checks").unwrap();
        (d, checks)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_self_destroying_monster_waits_for_its_substitute_to_leave() {
        let (d, checks) = self_destroy_with_a_substitute("Duel.Equip(0, c1, c0); gone = true");
        assert!(checks < 20, "the self-destruction nested: {checks} checks");
        assert_eq!(d.cards[1].location, field::GRAVE, "the substitute");
        assert_eq!(d.cards[0].location, field::GRAVE, "then the monster");
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_substitute_equipped_again_from_the_grave_does_not_stop_a_self_destruction() {
        // the second `Duel.Equip` leaves the reason of the first destruction on `c1`
        let (mut d, checks) = self_destroy_with_a_substitute(
            "Duel.Equip(0, c1, c0)
             Duel.Destroy(c0, 0x40)
             replaced = c0:IsLocation(4) and c1:IsLocation(0x10) and 1 or 0
             Duel.Equip(0, c1, c0)
             stale = c1:GetReason()
             gone = true",
        );
        assert_eq!(d.script_global_integer("replaced"), Some(1));
        let replaced = (c::REASON_DESTROY | c::REASON_REPLACE) as i64;
        assert_eq!(
            d.script_global_integer("stale").unwrap() & replaced,
            replaced
        );
        assert!(checks < 20, "the self-destruction nested: {checks} checks");
        assert_eq!(d.cards[1].location, field::GRAVE, "the substitute");
        assert_eq!(d.cards[0].location, field::GRAVE, "then the monster");
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_self_destroying_monster_without_a_substitute_is_destroyed() {
        let (d, checks) = self_destroy_with_a_substitute("gone = true");
        assert!(checks < 20, "the self-destruction nested: {checks} checks");
        assert_eq!(d.cards[1].location, field::MZONE, "not equipped");
        assert_eq!(d.cards[0].location, field::GRAVE);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_substitute_whose_destruction_was_replaced_does_not_stop_a_self_destruction() {
        // `c1` is destroyed for `c0` twice; the second time its own effect replaces that, which gives it back the
        // reason it had, the one of the first destruction
        let (mut d, checks) = self_destroy_with_a_substitute(&format!(
            "Duel.Equip(0, c1, c0)
             Duel.Destroy(c0, 0x40)
             Duel.Equip(0, c1, c0)
             kept = 0
             local r = Effect.CreateEffect(c1); r:SetType({}); r:SetCode({})
             r:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
                 if chk == 0 then return kept == 0 end
                 kept = kept + 1
                 return true
             end)
             c1:RegisterEffect(r)
             Duel.Destroy(c0, 0x40)
             stale = c1:IsLocation(8) and c1:GetReason() or 0
             gone = true",
            c::EFFECT_TYPE_SINGLE | c::EFFECT_TYPE_CONTINUOUS,
            c::EFFECT_DESTROY_REPLACE,
        ));
        assert_eq!(d.script_global_integer("kept"), Some(1));
        let replaced = (c::REASON_DESTROY | c::REASON_REPLACE) as i64;
        assert_eq!(
            d.script_global_integer("stale").unwrap() & replaced,
            replaced
        );
        assert!(checks < 20, "the self-destruction nested: {checks} checks");
        assert_eq!(d.cards[1].location, field::GRAVE, "the substitute");
        assert_eq!(d.cards[0].location, field::GRAVE, "then the monster");
    }

    /// At the start of the duel `setup` runs, then an effect of player 1 changes the face-up monster `c0` of player 1 to `to`.
    /// `guard(...)` makes an `EFFECT_CANNOT_TURN_SET` effect of `c0`, of the given type and target range. Returns the position of `c0` and
    /// what `Card.IsCanTurnSet` said just before.
    fn turn_set_by_effect(setup: &str, to: u64) -> (u64, bool) {
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: (c::TYPE_MONSTER | c::TYPE_NORMAL) as u32,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                None
            }
        }
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .card(NewCard {
                team: Player::One,
                duelist: 0,
                controller: Player::One,
                code: 1,
                location: Location::MZONE,
                sequence: 0,
                position: Position::FACEUP_ATTACK,
            })
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = format!(
            "FIELD, PLAYER_TARGET = {field}, {player_target}
             function guard(kind, s, o)
                 local e = Effect.CreateEffect(c0); e:SetType(kind); e:SetCode({code})
                 if s then e:SetRange(4); e:SetTargetRange(s, o) end
                 return e
             end
             local e = Effect.GlobalEffect(); e:SetType({continuous}); e:SetCode({startup})
             e:SetOperation(function()
                 {setup}
                 can = c0:IsCanTurnSet() and 1 or 0
                 Duel.ChangePosition(c0, {to})
             end)
             Duel.RegisterEffect(e, 0)",
            field = c::EFFECT_TYPE_FIELD,
            player_target = 0x800,
            code = c::EFFECT_CANNOT_TURN_SET,
            continuous = c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
            startup = c::EVENT_STARTUP,
        );
        assert!(d.load_script("=t", src.as_bytes()));
        d.start();
        for _ in 0..100 {
            if d.process() != crate::Status::Continue {
                break;
            }
        }
        assert_eq!(d.error(), None);
        let can = d.script_global_integer("can") == Some(1);
        (u64::from(d.cards[0].position), can)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn an_effect_cannot_turn_a_monster_face_down_when_that_is_forbidden() {
        let set = c::POS_FACEDOWN_DEFENSE;
        assert_eq!(turn_set_by_effect("", set), (set, true));
        let kept = (c::POS_FACEUP_ATTACK, false);
        // on the monsters (Light of Intervention)
        let field = "c0:RegisterEffect(guard(FIELD, 4, 4))";
        assert_eq!(turn_set_by_effect(field, set), kept);
        // on the player whose effect it is
        let player = |s, o| {
            format!("local g = guard(FIELD, {s}, {o}); g:SetProperty(PLAYER_TARGET); Duel.RegisterEffect(g, 0)")
        };
        assert_eq!(turn_set_by_effect(&player(1, 0), set), kept);
        assert_eq!(turn_set_by_effect(&player(0, 1), set), (set, true));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_forbidden_turn_set_leaves_the_other_position_changes_alone() {
        let field = "c0:RegisterEffect(guard(FIELD, 4, 4))";
        let defense = c::POS_FACEUP_DEFENSE;
        assert_eq!(turn_set_by_effect(field, defense), (defense, false));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn card_predicates_read_plain_state() {
        let card = NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::Two,
            code: 1,
            location: Location::DECK,
            sequence: 0,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(card)
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let src = b"local function b(x) return x and 1 or 0 end
            up = b(c0:IsFaceup()); down = b(c0:IsFacedown()); def = b(c0:IsDefensePos()); atk = b(c0:IsAttackPos())
            pos = b(c0:IsPosition(0x8)); pos2 = b(c0:IsPosition(0x1))
            con = b(c0:IsControler(1)); con2 = b(c0:IsControler(0))
            deck = b(c0:IsLocation(0x1)); hand = b(c0:IsLocation(0x2)); onf = b(c0:IsOnField())
            lv = b(c0:IsLevelBelow(4)); st = b(c0:IsStatus(0x4000000)); rs = b(c0:IsReason(1))";
        assert!(d.load_script("=t", src));
        let names = [
            "up", "down", "def", "atk", "pos", "pos2", "con", "con2", "deck", "hand", "onf", "lv",
            "st", "rs",
        ];
        let got: Vec<_> = names.iter().map(|n| d.script_global_integer(n)).collect();
        assert_eq!(got, [0, 1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 0, 0].map(Some));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn every_card_gets_a_lua_object() {
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(NewCard {
                team: Player::One,
                duelist: 0,
                controller: Player::One,
                code: 1,
                location: Location::DECK,
                sequence: 0,
                position: Position::FACEDOWN_DEFENSE,
            })
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        assert_ne!(h.strong, 0);
        d.lua_mut().set_global_object("c", &h);
        assert!(d.load_script("=t", b"ok = (c ~= nil) and 1 or 0"));
        assert_eq!(d.script_global_integer("ok"), Some(1));
    }

    #[test]
    fn zero_seed_is_rejected_like_the_c_api() {
        assert_eq!(
            Duel::builder(NoHost).build().err(),
            Some(BuildError::NullSeed)
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn builder_records_configuration() {
        let d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .flags(7)
            .player(
                Player::Two,
                PlayerConfig {
                    life_points: 4000,
                    ..PlayerConfig::default()
                },
            )
            .card(NewCard {
                team: Player::One,
                duelist: 0,
                controller: Player::One,
                code: 1,
                location: Location::DECK,
                sequence: 0,
                position: Position::FACEDOWN_DEFENSE,
            })
            .build()
            .unwrap();
        assert_eq!((d.card_count(), d.flags()), (1, 7));
        assert_eq!(d.player_config(Player::Two).life_points, 4000);
        assert_eq!(d.player_config(Player::One).life_points, 8000);
    }

    /// The player query reads the player effects the scripts check: a field effect with the player-target flag
    /// (`0x800`) on player 0 forbids its Special Summons only; a summon count limit of 2 leaves 2 Normal Summons.
    /// `QUERY_EFFECT_FLAGS` (md A9): each status icon flag follows the engine state its text names: the last move's
    /// reason (destroyed by battle, Fusion / Synchro Material, a temporary banishment), a revive limit not met in the
    /// GY, a face-up hand card, and an `EFFECT_CANNOT_TRIGGER` on the card. Unasked, nothing is written.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn the_effect_flags_query_follows_the_card_state() {
        use crate::card::QUERY_EFFECT_FLAGS;
        let at = |location, sequence| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location,
            sequence,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .card(at(Location::GRAVE, 0))
            .card(at(Location::GRAVE, 1))
            .card(at(Location::GRAVE, 2))
            .card(at(Location::REMOVED, 0))
            .card(at(Location::REMOVED, 1))
            .card(at(Location::HAND, 0))
            .card(at(Location::GRAVE, 3))
            .card(at(Location::GRAVE, 4))
            .build()
            .unwrap();
        let reason = |d: &mut Duel, i: usize, r: u64| d.cards[i].reason = r as u32;
        reason(&mut d, 0, c::REASON_DESTROY | c::REASON_BATTLE);
        reason(&mut d, 1, c::REASON_MATERIAL | c::REASON_FUSION);
        reason(&mut d, 2, c::REASON_MATERIAL | c::REASON_SYNCHRO);
        reason(&mut d, 3, c::REASON_EFFECT | c::REASON_TEMPORARY);
        reason(&mut d, 4, c::REASON_EFFECT);
        reason(&mut d, 6, c::REASON_DESTROY | c::REASON_EFFECT);
        // a revive limit (`Card.EnableReviveLimit`'s marker) on GY card 7 and a trigger lock on GY card 6
        for (i, code) in [(7, c::EFFECT_REVIVE_LIMIT), (6, c::EFFECT_CANNOT_TRIGGER)] {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object("c", &h);
            let src = format!("local e = Effect.CreateEffect(c); e:SetType(1); e:SetCode({code}); c:RegisterEffect(e)");
            assert!(d.load_script("=lock", src.as_bytes()));
        }
        let flags_of = |d: &mut Duel, loc: u32, seq: u32| -> Option<u32> {
            let b = d.query_card(0, loc, seq, QUERY_EFFECT_FLAGS)?;
            let mut at = 0;
            while at + 6 <= b.len() {
                let size = usize::from(u16::from_le_bytes([b[at], b[at + 1]]));
                let flag = u32::from_le_bytes(b[at + 2..at + 6].try_into().unwrap());
                if flag == QUERY_EFFECT_FLAGS {
                    return Some(u32::from_le_bytes(b[at + 6..at + 10].try_into().unwrap()));
                }
                at += 2 + size;
            }
            None
        };
        let (grave, removed, hand) = (
            field::GRAVE.into(),
            field::REMOVED.into(),
            field::HAND.into(),
        );
        assert_eq!(flags_of(&mut d, grave, 0), Some(card_flags::BY_BATTLE));
        assert_eq!(
            flags_of(&mut d, grave, 1),
            Some(card_flags::FUSION_MATERIAL)
        );
        assert_eq!(
            flags_of(&mut d, grave, 2),
            Some(card_flags::SYNCHRO_MATERIAL)
        );
        assert_eq!(
            flags_of(&mut d, removed, 0),
            Some(card_flags::TEMPORARY_BANISH)
        );
        assert_eq!(flags_of(&mut d, removed, 1), Some(0));
        assert_eq!(flags_of(&mut d, hand, 0), Some(card_flags::HAND_OPEN));
        assert_eq!(
            flags_of(&mut d, grave, 3),
            Some(card_flags::NEGATED),
            "destroyed by an effect: not by battle"
        );
        assert_eq!(flags_of(&mut d, grave, 4), Some(card_flags::CANNOT_REVIVE));
        // summoned by its procedure once: the limit is met
        d.cards[7].status |= c::STATUS_PROC_COMPLETE as u32;
        assert_eq!(flags_of(&mut d, grave, 4), Some(0));
        // a face-down hand card is not disclosed
        d.cards[5].position = c::POS_FACEDOWN_DEFENSE as u32;
        assert_eq!(flags_of(&mut d, hand, 0), Some(0));
        // not asked: not written
        let plain = d.query_card(0, grave, 0, 0).unwrap();
        assert_eq!(plain.len(), 7 + 6);
        let all = d.query_location(0, grave, QUERY_EFFECT_FLAGS);
        assert!(all.len() > 5 * 10, "every GY card carries the field");
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn the_player_query_reads_the_player_effects() {
        let mut d = Duel::builder(NoHost).seed([1, 2, 3, 4]).build().unwrap();
        let free = PlayerQuery {
            can_summon: true,
            can_set: true,
            can_special_summon: true,
            summons_left: 1,
            extra_summons: 0,
        };
        assert_eq!(d.query_player(0), Some(free));
        assert_eq!(d.query_player(2), None);
        let lock = |code: u32, value: u32| {
            format!(
                "local e = Effect.GlobalEffect(); e:SetType(2); e:SetProperty(0x800); e:SetCode({code});
                 e:SetTargetRange(1, 0); e:SetValue({value}); Duel.RegisterEffect(e, 0)"
            )
        };
        assert!(d.load_script("=sp", lock(22, 0).as_bytes()));
        assert!(d.load_script("=limit", lock(28, 2).as_bytes()));
        assert_eq!(
            d.query_player(0),
            Some(PlayerQuery {
                can_special_summon: false,
                summons_left: 2,
                ..free
            })
        );
        assert_eq!(d.query_player(1), Some(free));
        assert!(d.load_script("=ns", lock(20, 0).as_bytes()));
        assert!(d.load_script("=mset", lock(23, 0).as_bytes()));
        let q = d.query_player(0).unwrap();
        assert!(!q.can_summon && !q.can_set);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn shuffling_set_cards_reports_where_an_xyz_monster_with_materials_went() {
        use crate::message::Loc;
        struct Data;
        impl Host for Data {
            fn card_data(&mut self, code: u32) -> Option<CardData> {
                Some(CardData {
                    code,
                    card_type: (c::TYPE_MONSTER | c::TYPE_XYZ) as u32,
                    ..CardData::default()
                })
            }
            fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
                Some(Cow::Borrowed(b"function c1.initial_effect() end"))
            }
        }
        let place = |location, sequence| NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code: 1,
            location,
            sequence,
            position: Position::FACEDOWN_DEFENSE,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            .card(place(Location::MZONE, 0))
            .card(place(Location::MZONE, 1))
            .card(place(Location::GRAVE, 0))
            .build()
            .unwrap();
        for (i, name) in ["plain", "holder", "material"].into_iter().enumerate() {
            let h = d.cards[i].lua.clone();
            d.lua_mut().set_global_object(name, &h);
        }
        // at the start of the duel, `holder` gets a material and the two monsters are shuffled
        let src = format!(
            "local e = Effect.GlobalEffect(); e:SetType({}); e:SetCode({})
             e:SetOperation(function()
                 Duel.Overlay(holder, material)
                 Duel.ShuffleSetCard(Group.FromCards(plain, holder))
             end)
             Duel.RegisterEffect(e, 0)",
            c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
            c::EVENT_STARTUP
        );
        assert!(d.load_script("=t", src.as_bytes()));
        d.start();
        let mut moves = None;
        for _ in 0..100 {
            let Step::Messages(messages) = d.advance() else {
                break;
            };
            moves = messages.into_iter().find_map(|m| match m {
                Message::ShuffleSetCard { moves, .. } => Some(moves),
                _ => None,
            });
            if moves.is_some() {
                break;
            }
        }
        let moves = moves.expect("the set cards were shuffled");
        assert_eq!(d.cards[1].xyz_materials, [CardId(2)]);
        assert!(d.cards[0].xyz_materials.is_empty());
        let at = |sequence| Loc {
            controller: 0,
            location: c::LOCATION_MZONE as u8,
            sequence,
            position: c::POS_FACEDOWN_DEFENSE as u32,
        };
        assert_eq!(moves.from, [at(0), at(1)]);
        let now = d.cards[1].sequence;
        assert_ne!(now, 1, "this seed swaps the two monsters");
        let hidden = Loc {
            controller: 0,
            location: 0,
            sequence: 0,
            position: 0,
        };
        assert_eq!(moves.to, [hidden, at(now)]);
    }
}

/// `MSG_SWAP` for two cards of one controller and location trading sequences.
fn emit_swap(d: &mut Duel, before1: &Card, before2: &Card) {
    emit!(d, |w| {
        w.u8(crate::types::constants::MSG_SWAP as u8)
            .u32(before1.data.code);
        before1.write_info_location(w);
        w.u32(before2.data.code);
        before2.write_info_location(w);
    });
}
