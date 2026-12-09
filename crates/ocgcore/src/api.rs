//! Public API: `Host`, `DuelBuilder`, `Duel`.
//!
//! The engine behind `Duel::advance` is not ported yet; the API shape and
//! its validation are, so a consumer can already be written against it.

use crate::message::Message;
use crate::rng::Xoshiro256StarStar;
use crate::types::{Location, Player, Position};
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
        Self { life_points: 8000, starting_draw: 5, draw_per_turn: 1 }
    }
}

/// A card to place at duel creation. Upstream: `OCG_NewCardInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewCard {
    /// Team (0 or 1) the card belongs to.
    pub team: Player,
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
}

/// Creates a [`Duel`].
pub struct DuelBuilder<H: Host> {
    host: H,
    seed: [u64; 4],
    flags: u64,
    players: [PlayerConfig; 2],
    cards: Vec<NewCard>,
}

impl<H: Host> DuelBuilder<H> {
    /// Starts a builder with default player settings.
    pub fn new(host: H) -> Self {
        Self { host, seed: [0; 4], flags: 0, players: [PlayerConfig::default(); 2], cards: Vec::new() }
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
    /// Validates the configuration and creates the duel.
    ///
    /// # Errors
    /// [`BuildError::NullSeed`] if the seed is all zero (as `OCG_CreateDuel` rejects it).
    pub fn build(self) -> Result<Duel<H>, BuildError> {
        if self.seed == [0; 4] {
            return Err(BuildError::NullSeed);
        }
        Ok(Duel {
            host: self.host,
            rng: Xoshiro256StarStar::new(self.seed),
            flags: self.flags,
            players: self.players,
            cards: self.cards,
            started: false,
        })
    }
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
pub struct Duel<H: Host> {
    host: H,
    rng: Xoshiro256StarStar,
    flags: u64,
    players: [PlayerConfig; 2],
    cards: Vec<NewCard>,
    started: bool,
}

impl<H: Host> Duel<H> {
    /// Starts a builder.
    pub fn builder(host: H) -> DuelBuilder<H> {
        DuelBuilder::new(host)
    }

    /// Number of cards placed at creation.
    #[must_use]
    pub fn card_count(&self) -> usize {
        self.cards.len()
    }

    /// The configured rule flags.
    #[must_use]
    pub fn flags(&self) -> u64 {
        self.flags
    }

    /// The configuration of one player.
    #[must_use]
    pub fn player_config(&self, who: Player) -> PlayerConfig {
        self.players[usize::from(who.id())]
    }

    /// Draws from the duel's RNG; exposed so the generator can be checked against the oracle.
    pub fn next_random(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng.next_in_range(lo, hi)
    }

    /// The host this duel was built with.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// Advances the engine. **Not ported yet**: the processor is Phase 5+ of the plan.
    ///
    /// # Panics
    /// Always, via `todo!`, until the engine is ported.
    pub fn advance(&mut self) -> Step {
        self.started = true;
        todo!("engine: Phase 5 of RUST_PORT_PLAN.md")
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
    fn zero_seed_is_rejected_like_the_c_api() {
        assert_eq!(Duel::builder(NoHost).build().err(), Some(BuildError::NullSeed));
    }

    #[test]
    fn builder_records_configuration() {
        let d = Duel::builder(NoHost)
            .seed([1, 2, 3, 4])
            .flags(7)
            .player(Player::Two, PlayerConfig { life_points: 4000, ..PlayerConfig::default() })
            .card(NewCard {
                team: Player::One, controller: Player::One, code: 1,
                location: Location::DECK, sequence: 0, position: Position::FACEDOWN_DEFENSE,
            })
            .build()
            .unwrap();
        assert_eq!((d.card_count(), d.flags()), (1, 7));
        assert_eq!(d.player_config(Player::Two).life_points, 4000);
        assert_eq!(d.player_config(Player::One).life_points, 8000);
    }
}
