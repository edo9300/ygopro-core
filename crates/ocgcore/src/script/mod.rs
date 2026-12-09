//! Lua embedding. All `unsafe` in the crate lives under [`lua`].

pub mod lua;
pub mod debug;
pub mod group;
pub mod duel;

/// A script group. Upstream: `group`.
#[derive(Debug, Clone, Default)]
pub struct GroupData {
    /// The cards, ordered and distinct. Upstream: `group::container`.
    pub container: Vec<crate::ids::CardId>,
    /// The group's Lua object.
    pub lua: lua::ObjHandle,
    /// Position of the `GetFirst`/`GetNext` iterator; `container.len()` is the end.
    pub iterator: usize,
    /// Whether the iterator is stale. Upstream: `is_iterator_dirty`.
    pub iterator_dirty: bool,
    /// Upstream: `group::is_readonly`.
    pub read_only: bool,
}

impl GroupData {
    /// A group of these cards (sorted and without duplicates, like the C++ `card_set`).
    #[must_use]
    pub fn new(mut cards: Vec<crate::ids::CardId>) -> Self {
        cards.sort_unstable();
        cards.dedup();
        Self { container: cards, lua: lua::ObjHandle::default(), iterator: 0, iterator_dirty: true, read_only: false }
    }

    /// Inserts a card, keeping the order. Upstream: `container.insert`.
    pub fn insert(&mut self, card: crate::ids::CardId) {
        if let Err(at) = self.container.binary_search(&card) {
            self.container.insert(at, card);
        }
    }

    /// Removes a card if present. Upstream: `container.erase`.
    pub fn remove(&mut self, card: crate::ids::CardId) {
        if let Ok(at) = self.container.binary_search(&card) {
            self.container.remove(at);
        }
    }

    /// Whether the group holds the card. Upstream: `group::has_card`.
    #[must_use]
    pub fn has(&self, card: crate::ids::CardId) -> bool {
        self.container.binary_search(&card).is_ok()
    }
}
pub mod effect;
pub mod card;
