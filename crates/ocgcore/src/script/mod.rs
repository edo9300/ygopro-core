//! Lua embedding. All `unsafe` in the crate lives under [`lua`].

pub mod lua;
pub mod debug;
pub mod group;

/// A script group. Upstream: `group`.
#[derive(Debug, Clone, Default)]
pub struct GroupData {
    /// The cards, ordered and distinct. Upstream: `group::container`.
    pub container: Vec<crate::ids::CardId>,
    /// The group's Lua object.
    pub lua: lua::ObjHandle,
}
pub mod effect;
