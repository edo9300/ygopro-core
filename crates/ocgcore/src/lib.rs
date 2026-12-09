//! Rust port of the ygopro-core (ocgcore) duel engine.
//!
//! The C++ implementation at the repository root is the behavioural
//! specification; see `RUST_PORT_PLAN.md` for the porting strategy.

pub mod api;
pub mod card;
mod field;
pub mod message;
pub mod rng;
pub mod script;
pub mod types;
pub mod wire;
