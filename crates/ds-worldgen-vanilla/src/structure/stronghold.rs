//! Where a stronghold starts, and what it is built from.
//!
//! The stronghold set is the only one placed by rings: `concentric_rings` walks a circle around the world origin and
//! picks a preferred biome near each point. Everything here is the ring half; the pieces are next.
//!
//! The ring walk is the game's own: a `LegacyRandomSource` seeded with the level seed draws the starting angle, then
//! one distance per position, forking a random for each biome search. A position that the biome search moves is only
//! moved within 112 blocks, so the initial point is what says whether the walk is right.

use ds_noise::legacy::LegacyRandom;

/// The `concentric_rings` placement the pack writes for `minecraft:strongholds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rings {
    /// How many positions the walk produces.
    pub count: i32,
    /// The ring spacing in chunks, which every distance is a multiple of.
    pub distance: i32,
    /// How many positions share a ring before the walk widens.
    pub spread: i32,
}

impl Default for Rings {
    fn default() -> Self {
        // `data/minecraft/worldgen/structure_set/strongholds.json` in the 26.4 pack.
        Self {
            count: 128,
            distance: 32,
            spread: 3,
        }
    }
}

impl Rings {
    /// Every ring position, in the order the game walks them, in chunks.
    ///
    /// Each position is where the game starts looking for a preferred biome; the stronghold's own chunk is that
    /// position moved by the search, which reaches 112 blocks.
    pub fn positions(&self, seed: i64) -> Vec<(i32, i32)> {
        let mut random = LegacyRandom::new(seed);
        let mut angle = random.next_double() * std::f64::consts::TAU;
        let mut in_circle = 0;
        let mut circle = 0;
        let mut spread = self.spread;
        let mut positions = Vec::with_capacity(usize::try_from(self.count).unwrap_or(0));
        for index in 0..self.count {
            #[allow(clippy::cast_precision_loss)]
            let distance = f64::from(4 * self.distance + self.distance * circle * 6)
                + (random.next_double() - 0.5) * f64::from(self.distance) * 2.5;
            #[allow(clippy::cast_possible_truncation)]
            let x = (angle.cos() * distance).round() as i32;
            #[allow(clippy::cast_possible_truncation)]
            let z = (angle.sin() * distance).round() as i32;
            positions.push((x, z));
            // The game forks a random here for the biome search, which draws one long from the walk's random.
            let _fork = random.next_long();
            angle += std::f64::consts::TAU / f64::from(spread);
            in_circle += 1;
            if in_circle == spread {
                circle += 1;
                in_circle = 0;
                spread += 2 * spread / (circle + 1);
                spread = spread.min(self.count - index);
                angle += random.next_double() * std::f64::consts::TAU;
            }
        }
        positions
    }
}

#[cfg(test)]
mod tests {
    use super::Rings;

    /// The answer key at `/workspace/key3/stronghold` (seed 14) records its stronghold in chunk (109, 46), and the
    /// biome search found a preferred biome without moving: the walk's second position is that chunk.
    #[test]
    fn the_walk_lands_on_the_keys_stronghold() {
        let positions = Rings::default().positions(14);
        assert_eq!(positions.len(), 128);
        assert_eq!(positions[1], (109, 46));
    }
}
