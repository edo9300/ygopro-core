//! Domain types and the constants shared with scripts.

pub mod constants;
mod location;
mod player;

pub use location::{Location, Position};
pub use player::Player;
