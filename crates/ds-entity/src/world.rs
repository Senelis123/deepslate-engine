//! The little the entity code needs from the world: which blocks are solid where.
//!
//! Entities are not allowed to know what a chunk is. Collision asks one question per candidate position -
//! is this block solid - and the world answers. That keeps this crate testable without a chunk, and it
//! keeps the world's storage decisions out of the movement code.

/// The world as collision sees it.
pub trait BlockWorld {
    /// Whether the block at this position has a collision shape at all. Air and water do not; a fence and a
    /// stone block both do, and the difference between their shapes is a later refinement.
    fn is_solid(&self, x: i32, y: i32, z: i32) -> bool;
}

/// A world of nothing but a floor: solid below `ground_y`, empty above it. Every physics test can be
/// written against this, and a trajectory measured on a flat server world compares with it directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatWorld {
    pub ground_y: i32,
}

impl FlatWorld {
    /// A floor at `ground_y`: blocks at `ground_y - 1` and below are solid, `ground_y` and above are air.
    #[must_use]
    pub const fn new(ground_y: i32) -> Self {
        Self { ground_y }
    }
}

impl BlockWorld for FlatWorld {
    fn is_solid(&self, _x: i32, y: i32, _z: i32) -> bool {
        y < self.ground_y
    }
}

/// A world made of a listed set of solid blocks, for the tests that need a wall or a step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SolidBlocks {
    blocks: std::collections::BTreeSet<(i32, i32, i32)>,
}

impl SolidBlocks {
    /// An empty world: everything is air.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Make a block solid.
    pub fn set_solid(&mut self, x: i32, y: i32, z: i32) {
        self.blocks.insert((x, y, z));
    }

    /// Make a whole axis-aligned range of blocks solid, inclusive.
    pub fn fill(&mut self, from: (i32, i32, i32), to: (i32, i32, i32)) {
        for x in from.0.min(to.0)..=from.0.max(to.0) {
            for y in from.1.min(to.1)..=from.1.max(to.1) {
                for z in from.2.min(to.2)..=from.2.max(to.2) {
                    self.blocks.insert((x, y, z));
                }
            }
        }
    }
}

impl BlockWorld for SolidBlocks {
    fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.blocks.contains(&(x, y, z))
    }
}
