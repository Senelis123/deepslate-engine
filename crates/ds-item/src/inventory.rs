//! An inventory: a row of slots, and the two operations the game does on one.
//!
//! Adding is two passes, in this order, because the order is what a player sees: first every existing stack
//! of the same item is topped up, and only then does the item go into empty slots. Doing it the other way
//! round fills the hotbar with ones and twos while a stack of sixty-four sits in the backpack.

use crate::registry::{ItemId, ItemRegistry};
use crate::stack::ItemStack;

/// A fixed number of slots, each holding a stack.
#[derive(Debug, Clone)]
pub struct Inventory {
    slots: Vec<ItemStack>,
}

impl Inventory {
    /// An inventory with this many empty slots.
    #[must_use]
    pub fn new(slots: usize) -> Self {
        Self {
            slots: vec![ItemStack::EMPTY; slots],
        }
    }

    /// How many slots there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the inventory has no slots at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Whether every slot is empty.
    #[must_use]
    pub fn is_all_empty(&self) -> bool {
        self.slots.iter().all(ItemStack::is_empty)
    }

    /// The stack in a slot.
    #[must_use]
    pub fn slot(&self, index: usize) -> Option<&ItemStack> {
        self.slots.get(index)
    }

    /// Put a stack in a slot, replacing what was there.
    pub fn set_slot(&mut self, index: usize, stack: ItemStack) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = stack;
        }
    }

    /// The slots, in order.
    pub fn stacks(&self) -> impl Iterator<Item = &ItemStack> {
        self.slots.iter()
    }

    /// How many of an item the inventory holds.
    #[must_use]
    pub fn count(&self, item: ItemId) -> u32 {
        self.slots
            .iter()
            .filter(|stack| stack.item() == item)
            .map(|stack| u32::from(stack.count()))
            .sum()
    }

    /// Add a stack, topping up matching stacks first and using empty slots second.
    ///
    /// Returns what did not fit, which is the input stack when the inventory is full.
    pub fn add(&mut self, mut stack: ItemStack, registry: &ItemRegistry) -> ItemStack {
        if stack.is_empty() {
            return stack;
        }
        let max = max_stack_size(stack.item(), registry);
        for slot in &mut self.slots {
            if stack.is_empty() {
                break;
            }
            if slot.same_item_as(&stack) && !slot.is_empty() {
                let room = max.saturating_sub(slot.count());
                let moved = room.min(stack.count());
                if moved > 0 {
                    slot.set_count(slot.count() + moved);
                    stack.set_count(stack.count() - moved);
                }
            }
        }
        for slot in &mut self.slots {
            if stack.is_empty() {
                break;
            }
            if slot.is_empty() {
                let moved = max.min(stack.count());
                *slot = ItemStack::with_damage(stack.item(), moved, stack.damage());
                stack.set_count(stack.count() - moved);
            }
        }
        stack
    }

    /// Take up to `count` of an item out of the inventory, returning how many were taken.
    pub fn remove(&mut self, item: ItemId, count: u8) -> u8 {
        let mut left = count;
        for slot in &mut self.slots {
            if left == 0 {
                break;
            }
            if slot.item() == item && !slot.is_empty() {
                let taken = left.min(slot.count());
                slot.set_count(slot.count() - taken);
                left -= taken;
            }
        }
        count - left
    }
}

/// The most one stack of an item holds, which is the item's own component.
fn max_stack_size(item: ItemId, registry: &ItemRegistry) -> u8 {
    registry
        .item_by_id(item)
        .map_or(1, |item| item.max_stack_size().max(1))
}
