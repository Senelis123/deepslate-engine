//! A block state's identity, and the view of one state the registry hands out.

use crate::registry::{Block, BlockRegistry};

/// The id the game gives one block state: dense from zero, in block registry order.
///
/// It is the number a chunk's palette stores and the number the protocol sends, so it is an id in the
/// protocol's sense, not an index this crate invented. `StateId(0)` is `minecraft:air`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateId(u32);

impl StateId {
    /// The id with this raw number.
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// The number itself.
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for StateId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One state, borrowed from the registry: the block it belongs to and its values.
#[derive(Debug, Clone, Copy)]
pub struct StateView<'a> {
    registry: &'a BlockRegistry,
    id: StateId,
}

impl<'a> StateView<'a> {
    /// A view of one state, which the registry has already checked exists.
    pub(crate) fn new(registry: &'a BlockRegistry, id: StateId) -> Self {
        Self { registry, id }
    }

    /// The state's id.
    #[must_use]
    pub fn id(self) -> StateId {
        self.id
    }

    /// The block the state belongs to.
    #[must_use]
    pub fn block(self) -> &'a Block {
        self.registry.block_of_state(self.id)
    }

    /// The block's name.
    #[must_use]
    pub fn name(self) -> &'a str {
        self.block().name()
    }

    /// The value of one property, or `None` if the block has no such property.
    #[must_use]
    pub fn value(self, property: &str) -> Option<&'a str> {
        let block = self.block();
        let index = block.property_index(property)?;
        let values = self.registry.values_of(self.id);
        block.properties()[index].value_at(values[index])
    }

    /// The property names and values, in property order.
    pub fn values(self) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
        let block = self.block();
        let values = self.registry.values_of(self.id);
        block
            .properties()
            .iter()
            .zip(values.iter().copied())
            .map(|(property, index)| (property.name(), property.value_at(index).unwrap_or("")))
    }

    /// Whether this is the block's default state.
    #[must_use]
    pub fn is_default(self) -> bool {
        self.block().default_state() == self.id
    }
}
