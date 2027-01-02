//! The block state registry, and the tags a block behaviour asks about.
//!
//! A Minecraft block is not a name: `minecraft:oak_log` is three states, `minecraft:note_block` is 1350, and
//! the game numbers all 37,840 of them in one dense space. That number is the identity a chunk palette
//! stores and the protocol sends, so this crate owns it: it reads the game's own reports, checks that the
//! numbering is exactly the cartesian product the properties describe, and answers both directions -
//! name and properties to id, id back to name and properties.
//!
//! What it does not do: it says nothing about how a block behaves. Behaviour is `ds-block`'s next layer and
//! it needs the state identity this crate provides, not the other way round.

mod error;
mod property;
mod registry;
mod state;
mod tags;
mod text;

pub use error::{RegistryError, StateError};
pub use property::{Property, PropertyKind};
pub use registry::{Block, BlockRegistry};
pub use state::{StateId, StateView};
pub use tags::BlockTags;
