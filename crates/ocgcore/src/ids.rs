//! Typed ids of the objects scripts can hold.

pub use crate::card::CardId;

/// Id of an effect. Effects are freed by the core (`delete_effect`), so the slot map that backs
/// this id is generational; until it exists the id is the raw registry id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EffectId(pub(crate) u32);

/// Id of a group. Groups scripts create are freed when Lua collects them (`Duel::free_collected_groups`); ids are never
/// reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupId(pub(crate) u32);
