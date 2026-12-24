//! Lua embedding. All `unsafe` in the crate lives under [`lua`].

pub mod debug;
pub mod duel;
pub mod group;
pub mod lua;
pub mod names;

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

/// Hashes the consecutive ids of a [`GroupStore`]: the default hasher is measurably slower in script-heavy duels.
#[derive(Debug, Default)]
struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_usize(usize::from(b));
        }
    }
    fn write_usize(&mut self, id: usize) {
        self.0 = (self.0 ^ id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// The live groups by id. Ids count up and are never reused, so the id of a freed group finds nothing.
#[derive(Debug, Default)]
pub(crate) struct GroupStore {
    live: std::collections::HashMap<usize, GroupData, std::hash::BuildHasherDefault<IdHasher>>,
    next: u32,
}

impl GroupStore {
    pub(crate) fn push(&mut self, group: GroupData) -> crate::ids::GroupId {
        let id = self.next;
        self.next = id.checked_add(1).expect("group count fits u32");
        self.live.insert(id as usize, group);
        crate::ids::GroupId(id)
    }

    pub(crate) fn remove(&mut self, id: crate::ids::GroupId) {
        self.live.remove(&(id.0 as usize));
    }

    pub(crate) fn get(&self, id: usize) -> Option<&GroupData> {
        self.live.get(&id)
    }

    pub(crate) fn get_mut(&mut self, id: usize) -> Option<&mut GroupData> {
        self.live.get_mut(&id)
    }

    /// The live groups, in no particular order.
    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut GroupData> {
        self.live.values_mut()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }
}

impl std::ops::Index<usize> for GroupStore {
    type Output = GroupData;
    fn index(&self, id: usize) -> &GroupData {
        self.get(id).expect("the group is live")
    }
}

impl std::ops::IndexMut<usize> for GroupStore {
    fn index_mut(&mut self, id: usize) -> &mut GroupData {
        self.get_mut(id).expect("the group is live")
    }
}

impl GroupData {
    /// A group of these cards (sorted and without duplicates, like the C++ `card_set`).
    #[must_use]
    pub fn new(mut cards: Vec<crate::ids::CardId>) -> Self {
        cards.sort_unstable();
        cards.dedup();
        Self {
            container: cards,
            lua: lua::ObjHandle::default(),
            iterator: 0,
            iterator_dirty: true,
            read_only: false,
        }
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
pub mod card;
pub mod effect;
mod refs;

/// `__unported("Table.Name")`: a script called an upstream function that is not ported.
fn unported(cx: &mut lua::Cx<'_>) -> Result<lua::Flow, lua::ScriptError> {
    let name = cx.display_string(1).unwrap_or_default();
    if let Some(h) = cx.context::<lua::DuelHandle>() {
        h.duel().note_unported(&name);
    }
    Ok(lua::Flow::Return)
}

/// Gives every upstream script function that no library registered a stub that records the call
/// (the duel then refuses to continue; see `Duel::process`). Call after all libraries registered.
pub fn install_unported_stubs(state: &mut lua::State) {
    state.register("__unported", unported);
    let mut code = String::new();
    for (table, list) in [
        ("Card", names::CARD),
        ("Debug", names::DEBUG),
        ("Duel", names::DUEL),
        ("Effect", names::EFFECT),
        ("Group", names::GROUP),
    ] {
        for name in list {
            code.push_str(&format!("if rawget({table}, \"{name}\") == nil then rawset({table}, \"{name}\", function() __unported(\"{table}.{name}\") end) end\n"));
        }
    }
    state
        .exec(code.as_bytes(), "=unported")
        .expect("the stub installer is valid Lua");
}
