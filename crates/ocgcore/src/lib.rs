//! Rust port of the ygopro-core (ocgcore) duel engine.
//!
//! The C++ implementation at the repository root is the behavioural
//! specification; see `RUST_PORT_PLAN.md` for the porting strategy.

pub mod api;
pub mod card;
mod card_link;
mod card_props;
mod chain;
pub(crate) mod field;
pub mod effect_logic;
pub mod effects;
pub mod ids;
pub mod message;
mod processor;
mod zones;
pub use processor::Status;
pub mod rng;
pub mod script;
pub mod types;
pub mod wire;
