//! The End's outer islands: a height field built from simplex noise and a fixed lattice of island centres.
//!
//! The height at a point is the best of a fixed grid of candidate islands: for each of the 25 by 25 cells
//! around the point, if the cell is far enough out and the noise there dips below a threshold, the cell makes
//! an island whose height falls off with distance. This is what `minecraft:end_outer_islands` evaluates.

use crate::legacy::LegacyRandom;
use crate::simplex::SimplexNoise;

/// How many legacy values the game draws before building the island noise.
const SKIPPED_DRAWS: u32 = 17_292;

/// The island height field.
#[derive(Debug, Clone)]
pub struct EndIslands {
    noise: SimplexNoise,
}

impl EndIslands {
    /// Build the field from a world seed.
    #[must_use]
    pub fn new(world_seed: i64) -> Self {
        let mut random = LegacyRandom::new(world_seed);
        random.consume_count(SKIPPED_DRAWS);
        EndIslands {
            noise: SimplexNoise::new(&mut random),
        }
    }

    /// The height of the island field at a lattice cell, before the density conversion.
    fn height_value(&self, x: i32, z: i32) -> f32 {
        let cell_x = x / 2;
        let cell_z = z / 2;
        let offset_x = x % 2;
        let offset_z = z % 2;
        let mut height = -100.0_f32;
        for step_x in -12_i32..=12 {
            for step_z in -12_i32..=12 {
                let island_x = i64::from(cell_x + step_x);
                let island_z = i64::from(cell_z + step_z);
                if island_x * island_x + island_z * island_z <= 4096 {
                    continue;
                }
                if self.noise.get(island_x as f64, island_z as f64) >= -0.9 {
                    continue;
                }
                let falloff = ((island_x as f32).abs() * 3439.0 + (island_z as f32).abs() * 147.0)
                    % 13.0
                    + 9.0;
                let distance_x = (offset_x - step_x * 2) as f32;
                let distance_z = (offset_z - step_z * 2) as f32;
                let candidate =
                    100.0 - (distance_x * distance_x + distance_z * distance_z).sqrt() * falloff;
                let candidate = candidate.clamp(-100.0, 80.0);
                height = height.max(candidate);
            }
        }
        height
    }

    /// The density value at a point, which is the height scaled into the range the End uses.
    #[must_use]
    pub fn at(&self, x: f64, z: f64) -> f32 {
        // The game divides the block coordinate by eight with integer division, which truncates towards zero
        // rather than flooring: at negative coordinates the two are different cells.
        let cell_x = (x as i32) / 8;
        let cell_z = (z as i32) / 8;
        (self.height_value(cell_x, cell_z) - 8.0) / 128.0
    }
}
