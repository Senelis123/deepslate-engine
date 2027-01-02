//! The game's block tags, resolved: the sets a block behaviour asks about.
//!
//! A behaviour rarely asks "is this block stone". It asks whether the block is replaceable, whether it can
//! be mined with a pickaxe, whether it is a plank. Those are tags, and a tag is the game's own data rather
//! than a list written here, so the answer moves when the game's data moves.

use std::path::Path;

use ds_tag::{TagError, TagSet};

/// Every block tag the data pack defines, with nested tags expanded.
#[derive(Debug, Clone)]
pub struct BlockTags {
    set: TagSet,
}

impl BlockTags {
    /// Read the block tags from a directory of tag files.
    pub fn load(dir: &Path) -> Result<Self, TagError> {
        Ok(Self {
            set: TagSet::load(dir, "minecraft")?,
        })
    }

    /// The tags themselves.
    #[must_use]
    pub fn set(&self) -> &TagSet {
        &self.set
    }

    /// Whether a block is in a tag.
    #[must_use]
    pub fn is_in(&self, tag: &str, block: &str) -> bool {
        self.set.contains(tag, block)
    }

    /// Whether a block can be replaced by what is placed into it - air, water, grass, snow and the rest.
    #[must_use]
    pub fn is_replaceable(&self, block: &str) -> bool {
        self.is_in("minecraft:replaceable", block)
    }

    /// Whether a block is mined faster by a tool in the named tier tag, for example
    /// `minecraft:mineable/pickaxe`.
    #[must_use]
    pub fn is_mineable_with(&self, tag: &str, block: &str) -> bool {
        self.is_in(tag, block)
    }
}
