//! One stack of items: what is in a slot.
//!
//! A stack is an item, a count and its damage. The rule that matters is the one the game applies when it
//! merges two stacks: same item and same damage merge, and never past the item's own maximum, which is the
//! item's component rather than a constant here. An empty stack is the item at id zero with a count of
//! zero - the game's own representation, kept so that a slot always holds a stack rather than an option.

use crate::error::ItemError;
use crate::registry::{ItemId, ItemRegistry};

/// A count of one item, with its damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemStack {
    item: ItemId,
    count: u8,
    damage: u32,
}

impl ItemStack {
    /// The empty stack: `minecraft:air`, count zero.
    pub const EMPTY: Self = Self {
        item: ItemId::new(0),
        count: 0,
        damage: 0,
    };

    /// A stack of `count` of an item.
    #[must_use]
    pub fn new(item: ItemId, count: u8) -> Self {
        Self {
            item,
            count,
            damage: 0,
        }
    }

    /// A stack with damage already on it.
    #[must_use]
    pub fn with_damage(item: ItemId, count: u8, damage: u32) -> Self {
        Self {
            item,
            count,
            damage,
        }
    }

    /// The item in the stack.
    #[must_use]
    pub fn item(&self) -> ItemId {
        self.item
    }

    /// How many there are.
    #[must_use]
    pub fn count(&self) -> u8 {
        self.count
    }

    /// How much damage the stack has taken.
    #[must_use]
    pub fn damage(&self) -> u32 {
        self.damage
    }

    /// Whether the stack holds nothing, which is either a zero count or the air item.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0 || self.item.raw() == 0
    }

    /// Set how many there are.
    pub fn set_count(&mut self, count: u8) {
        self.count = count;
    }

    /// Whether two stacks hold the same item with the same damage, so one may be added to the other.
    #[must_use]
    pub fn same_item_as(&self, other: &Self) -> bool {
        self.item == other.item && self.damage == other.damage
    }

    /// Take `amount` off this stack and return them as their own stack.
    #[must_use]
    pub fn split(&mut self, amount: u8) -> Self {
        let taken = amount.min(self.count);
        self.count -= taken;
        Self::with_damage(self.item, taken, self.damage)
    }
}

impl ItemRegistry {
    /// A stack of a named item, refusing a count the item does not allow.
    pub fn stack(&self, name: &str, count: u8) -> Result<ItemStack, ItemError> {
        let id = self
            .id(name)
            .ok_or_else(|| ItemError::UnknownItem(name.to_owned()))?;
        let item = self
            .item_by_id(id)
            .ok_or_else(|| ItemError::UnknownItem(name.to_owned()))?;
        if count > item.max_stack_size() {
            return Err(ItemError::Stack {
                item: name.to_owned(),
                message: format!(
                    "{count} is more than the {} one stack holds",
                    item.max_stack_size()
                ),
            });
        }
        Ok(ItemStack::new(id, count))
    }
}
