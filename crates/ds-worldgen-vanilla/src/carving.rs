//! The carving mask: which blocks of a chunk the carvers remove.
//!
//! The layout is the game's own, column-major, so that a carved column is contiguous in memory:
//!
//! ```text
//! index = (y - min_y) + (z + (x << 4)) * height
//! ```
//!
//! A mask is built for one chunk, with a vertical span the generator decides: the anchor's span, one block in
//! from the bottom and seven in from the top. Carving outside the span is dropped rather than clamped, which is
//! what the game's bit set does too, because a shape that reaches past the span has nothing to remove there.

use crate::carver::CarveOutput;

/// Which blocks of one chunk a carving removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarvingMask {
    min_y: i32,
    height: i32,
    bits: Vec<u64>,
}

impl CarvingMask {
    /// A mask covering `min_y` up to but not including `max_y`.
    #[must_use]
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = (max_y - min_y).max(0);
        let count = 16 * 16 * height as usize;
        Self {
            min_y,
            height,
            bits: vec![0; count.div_ceil(64)],
        }
    }

    /// The lowest height this mask covers.
    #[must_use]
    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    /// One past the highest height this mask covers.
    #[must_use]
    pub fn max_y(&self) -> i32 {
        self.min_y + self.height
    }

    /// The position of a block in the mask, or nothing if it is outside the chunk or the span.
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        let offset = y - self.min_y;
        if offset < 0 || offset >= self.height {
            return None;
        }
        let index = offset as usize + ((z + (x << 4)) * self.height) as usize;
        (index < 16 * 16 * self.height as usize).then_some(index)
    }

    /// Remove the block at a local position.
    pub fn set(&mut self, x: i32, y: i32, z: i32) {
        if let Some(index) = self.index(x, y, z) {
            self.bits[index / 64] |= 1 << (index % 64);
        }
    }

    /// Whether the block at a local position was removed.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        self.index(x, y, z)
            .is_some_and(|index| self.bits[index / 64] & (1 << (index % 64)) != 0)
    }

    /// How many blocks were removed.
    #[must_use]
    pub fn count(&self) -> usize {
        self.bits
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }
}

impl CarveOutput for CarvingMask {
    fn carve(&mut self, x: i32, y: i32, z: i32) {
        self.set(x, y, z);
    }

    fn min_y(&self) -> i32 {
        self.min_y
    }

    fn max_y(&self) -> i32 {
        self.max_y()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_holds_the_blocks_that_were_set() {
        let mut mask = CarvingMask::new(-64, 320);
        assert_eq!(mask.count(), 0);
        mask.set(3, 12, 7);
        assert!(mask.contains(3, 12, 7));
        assert_eq!(mask.count(), 1);
        assert!(!mask.contains(3, 13, 7));
        mask.set(3, 12, 7);
        assert_eq!(mask.count(), 1, "setting the same block twice is one block");
    }

    /// The layout is column-major, so the span of one column is contiguous and a column's neighbours are one
    /// `height` apart. That is the property the game's index has and the reason this one copies it.
    #[test]
    fn the_layout_is_column_major() {
        let mask = CarvingMask::new(-64, 320);
        let height = 384;
        let index = |x: i32, y: i32, z: i32| mask.index(x, y, z).expect("inside the mask");
        assert_eq!(index(0, -64, 0), 0);
        assert_eq!(index(0, -63, 0), 1);
        assert_eq!(index(0, -64, 1), height as usize);
        assert_eq!(index(1, -64, 0), 16 * height as usize);
        assert_eq!(
            index(15, 319, 15),
            255 * height as usize + height as usize - 1
        );
    }

    #[test]
    fn nothing_outside_the_chunk_or_the_span_is_carved() {
        let mut mask = CarvingMask::new(-64, 320);
        mask.set(-1, 0, 0);
        mask.set(16, 0, 0);
        mask.set(0, -65, 0);
        mask.set(0, 320, 0);
        assert_eq!(mask.count(), 0);
        assert!(!mask.contains(-1, 0, 0));
    }
}
