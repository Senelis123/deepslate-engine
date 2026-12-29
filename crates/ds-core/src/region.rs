//! Region addressing. Regions are the unit of parallelism and the unit of IO, so the mapping from
//! a chunk to its region has to be exact for negative coordinates too.

/// Chunks along one side of a region: 32, so a region holds 1024 chunks.
pub const CHUNKS_PER_REGION: i32 = 32;

/// log2 of [`CHUNKS_PER_REGION`].
pub const REGION_SHIFT: u32 = 5;

/// The region a chunk belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RegionKey {
    pub x: i32,
    pub z: i32,
}

impl RegionKey {
    /// The region holding the given chunk. Arithmetic shift, so negative coordinates floor rather
    /// than truncate: chunk -1 belongs to region -1, not region 0.
    #[must_use]
    pub fn of(chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            x: chunk_x >> REGION_SHIFT,
            z: chunk_z >> REGION_SHIFT,
        }
    }

    /// The chunk coordinates of this region's north-west corner.
    #[must_use]
    pub fn origin(&self) -> (i32, i32) {
        (self.x << REGION_SHIFT, self.z << REGION_SHIFT)
    }

    /// Whether a chunk is inside this region.
    #[must_use]
    pub fn contains(&self, chunk_x: i32, chunk_z: i32) -> bool {
        Self::of(chunk_x, chunk_z) == *self
    }
}
