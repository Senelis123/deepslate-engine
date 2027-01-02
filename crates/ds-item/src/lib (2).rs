//! Items, stacks, inventories and the crafting recipes the game ships.
//!
//! An item is an id and a set of components. In this version the components are the game's own data, so the
//! facts that decide what a stack does - how many fit in one, how much damage it takes, what eating it
//! restores - are read from the game's report rather than written here, and a version bump that changes them
//! fails a test instead of going unnoticed.
//!
//! On top of that sit the three things a container needs: a stack that knows when two stacks merge, an
//! inventory that tops up existing stacks before it uses empty slots, and the crafting recipes, matched
//! against a grid the way the game matches them - pattern over grid, both ways round, with every cell outside
//! the pattern required to be empty.

mod error;
mod grid;
mod ingredient;
mod inventory;
mod recipe;
mod registry;
mod stack;

pub use error::ItemError;
pub use grid::{CraftingGrid, matches};
pub use ingredient::Ingredient;
pub use inventory::Inventory;
pub use recipe::{Recipe, RecipeBook, RecipeResult, ShapedRecipe, ShapelessRecipe};
pub use registry::{Food, Item, ItemId, ItemRegistry, Tool};
pub use stack::ItemStack;
