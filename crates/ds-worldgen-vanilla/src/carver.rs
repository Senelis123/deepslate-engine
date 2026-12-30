//! Whether a carver starts in a chunk, which is the part of carving that is not geometry.
//!
//! Carving is done chunk by chunk over a neighbourhood: a chunk is carved by every carver its own biomes list,
//! for every chunk within eight of it, and whether a particular pair starts is a single draw. That draw is what
//! this module decides, because it is where a wrong seed shows up as a world with the right caves in the wrong
//! places.
//!
//! The draw is `nextFloat() <= probability` on a legacy random source seeded by the world seed plus the carver's
//! index in its chunk's list, mixed with the chunk's coordinates. The floats here are compared against the
//! game's own, exactly, in `ds_noise::legacy`.

use ds_noise::legacy::LegacyRandom;

use crate::provider::FloatProvider;

/// How far a chunk's carvers reach: a carving started up to eight chunks away can reach this one.
pub const CARVER_REACH: i32 = 8;

/// One carver a chunk's biomes ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct Carver {
    /// The carver's id, as the pack names it.
    pub id: String,
    /// How often it starts, which is the `probability` in its configuration.
    pub probability: f32,
}

/// The float a carver's start decision is made against, for a chunk and its index in the list.
#[must_use]
pub fn start_draw(world_seed: i64, carver_index: i64, chunk_x: i32, chunk_z: i32) -> f32 {
    let mut random = LegacyRandom::new(0);
    random.set_large_feature_seed(world_seed.wrapping_add(carver_index), chunk_x, chunk_z);
    random.next_float()
}

/// Whether this carver starts in this chunk.
#[must_use]
pub fn starts(
    world_seed: i64,
    carver_index: i64,
    chunk_x: i32,
    chunk_z: i32,
    carver: &Carver,
) -> bool {
    start_draw(world_seed, carver_index, chunk_x, chunk_z) <= carver.probability
}

/// Every carving that starts in the neighbourhood of a chunk, as the carver's index in the list and the chunk it
/// starts in.
///
/// The list is the carvers of the chunk being generated, not of the chunk the carving starts in, which is why the
/// caller passes one list: the game asks each chunk's biomes for the carvers and then reaches into the
/// neighbourhood with them.
#[must_use]
pub fn starts_around(
    world_seed: i64,
    chunk_x: i32,
    chunk_z: i32,
    carvers: &[Carver],
) -> Vec<(usize, i32, i32)> {
    let mut started = Vec::new();
    for offset_x in -CARVER_REACH..=CARVER_REACH {
        for offset_z in -CARVER_REACH..=CARVER_REACH {
            let source_x = chunk_x + offset_x;
            let source_z = chunk_z + offset_z;
            for (index, carver) in carvers.iter().enumerate() {
                if starts(world_seed, index as i64, source_x, source_z, carver) {
                    started.push((index, source_x, source_z));
                }
            }
        }
    }
    started
}

/// The thickness a cave tunnel gets, with the game's occasional widening.
///
/// One draw of the configured distribution, and then, one time in ten, a second widening drawn as the product of
/// two more floats: the game's "weird thickness" bias, which is what makes a few caves much wider than the rest.
pub fn thickness_with_bias(
    thickness: &FloatProvider,
    weird: bool,
    random: &mut LegacyRandom,
) -> f32 {
    let mut value = thickness.sample(random);
    if weird && random.next_int_bounded(10) == 0 {
        value *= random.next_float() * random.next_float() * 3.0 + 1.0;
    }
    value
}

/// Whether a cave leaves a block alone: below the tunnel's floor, or outside its ellipsoid.
///
/// The floor is a height in the tunnel's own normalized space, not a block height, which is why a cave's floor
/// slopes with the tunnel rather than being flat.
#[must_use]
pub fn skip_below_floor(offset_x: f64, offset_y: f64, offset_z: f64, floor: f64) -> bool {
    if offset_y <= floor {
        return true;
    }
    offset_x * offset_x + offset_y * offset_y + offset_z * offset_z >= 1.0
}

/// Where a carving writes its blocks: a chunk, in the game, and a list of positions in a comparison.
pub trait CarveOutput {
    /// Remove the block at a local chunk position and an absolute height.
    fn carve(&mut self, x: i32, y: i32, z: i32);
    /// The lowest height this output will take.
    fn min_y(&self) -> i32;
    /// The highest height this output will take.
    fn max_y(&self) -> i32;
}

/// The blocks one ellipsoid covers, which is what every carver carves with.
///
/// The ellipsoid is centred at a block coordinate, scaled to a radius on each axis, and clipped to one chunk. The
/// vertical loop runs downwards and stops one above the ellipsoid's bottom, which is not symmetric with the top
/// and is exactly what the game does.
#[allow(clippy::too_many_arguments)]
pub fn carve_ellipsoid(
    chunk_x: i32,
    chunk_z: i32,
    x: f64,
    y: f64,
    z: f64,
    radius_xz: f64,
    radius_y: f64,
    out: &mut impl CarveOutput,
    skip: impl Fn(f64, f64, f64, i32) -> bool,
) {
    let middle_x = chunk_x * 16 + 8;
    let middle_z = chunk_z * 16 + 8;
    let reach = 16.0 + radius_xz * 2.0;
    if (x - f64::from(middle_x)).abs() > reach || (z - f64::from(middle_z)).abs() > reach {
        return;
    }
    let min_x = chunk_x * 16;
    let min_z = chunk_z * 16;
    let from_x = ((x - radius_xz).floor() as i32 - min_x - 1).max(0);
    let to_x = ((x + radius_xz).floor() as i32 - min_x).min(15);
    let from_y = ((y - radius_y).floor() as i32 - 1).max(out.min_y());
    let to_y = ((y + radius_y).floor() as i32 + 1).min(out.max_y());
    let from_z = ((z - radius_xz).floor() as i32 - min_z - 1).max(0);
    let to_z = ((z + radius_xz).floor() as i32 - min_z).min(15);
    for local_x in from_x..=to_x {
        let block_x = f64::from(min_x + local_x) + 0.5;
        let offset_x = (block_x - x) / radius_xz;
        for local_z in from_z..=to_z {
            let block_z = f64::from(min_z + local_z) + 0.5;
            let offset_z = (block_z - z) / radius_xz;
            if offset_x * offset_x + offset_z * offset_z >= 1.0 {
                continue;
            }
            let mut height = to_y;
            while height > from_y {
                // The vertical centre sits half a block below the height, not above it: horizontal offsets
                // add half a block and vertical ones subtract it.
                let offset_y = (f64::from(height) - 0.5 - y) / radius_y;
                if !skip(offset_x, offset_y, offset_z, height) {
                    out.carve(local_x, height, local_z);
                }
                height -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recorder {
        positions: Vec<(i32, i32, i32)>,
    }

    impl CarveOutput for Recorder {
        fn carve(&mut self, x: i32, y: i32, z: i32) {
            self.positions.push((x, y, z));
        }
        fn min_y(&self) -> i32 {
            -64
        }
        fn max_y(&self) -> i32 {
            319
        }
    }

    #[test]
    fn an_ellipsoid_carves_the_games_blocks() {
        // The game's own list for this ellipsoid in chunk (0, 0): 185 blocks, the first of them at the top of the
        // ellipsoid and the loop running downwards from there.
        let mut out = Recorder {
            positions: Vec::new(),
        };
        carve_ellipsoid(0, 0, 8.5, 40.5, 8.5, 4.0, 3.0, &mut out, |dx, dy, dz, _| {
            dx * dx + dy * dy + dz * dz >= 1.0
        });
        assert_eq!(out.positions.len(), 185);
        assert_eq!(out.positions[0], (5, 42, 6));
        assert_eq!(out.positions[184], (11, 40, 10));
    }

    #[test]
    fn the_weird_thickness_bias_draws_the_games_values() {
        // Six draws in a row from one source, seed 430752881, with the bias on: the game's own numbers.
        let thickness = FloatProvider::Trapezoid {
            min: 0.0,
            max: 3.0,
            plateau: 1.0,
        };
        let mut random = LegacyRandom::new(430_752_881);
        let expected = [
            1.099_161_4_f32,
            1.138_608_3,
            0.733_059_3,
            1.966_206_4,
            1.938_314_3,
            1.061_562_8,
        ];
        for value in expected {
            assert_eq!(thickness_with_bias(&thickness, true, &mut random), value);
        }
    }

    #[test]
    fn a_cave_skips_what_is_below_its_floor_or_outside_it() {
        assert!(skip_below_floor(0.0, -0.9, 0.0, -0.5));
        assert!(!skip_below_floor(0.0, 0.0, 0.0, -0.5));
        assert!(skip_below_floor(0.8, 0.8, 0.0, -0.5));
        assert!(!skip_below_floor(0.5, 0.5, 0.5, -0.5));
    }

    #[test]
    fn the_draws_are_the_games() {
        // Seed 430752881; the game's own floats for these chunks and indices.
        assert_eq!(start_draw(430_752_881, 0, 0, 0), 0.166_888_12);
        assert_eq!(start_draw(430_752_881, 0, -1, -1), 0.807_065_67);
        assert_eq!(start_draw(430_752_881, 2, 5, -7), 0.058_705_032);
        assert_eq!(start_draw(430_752_881, 1, -21, -21), 0.774_628_2);
    }

    #[test]
    fn a_draw_at_the_probability_starts_and_one_above_it_does_not() {
        let cave = Carver {
            id: "minecraft:cave".to_owned(),
            probability: 0.166_888_12,
        };
        assert!(starts(430_752_881, 0, 0, 0, &cave));
        let never = Carver {
            id: "minecraft:cave".to_owned(),
            probability: 0.0,
        };
        assert!(!starts(430_752_881, 0, 0, 0, &never));
        let always = Carver {
            id: "minecraft:cave".to_owned(),
            probability: 1.0,
        };
        assert!(starts(430_752_881, 0, 0, 0, &always));
    }

    #[test]
    fn the_neighbourhood_is_seventeen_chunks_each_way() {
        let carvers = [Carver {
            id: "minecraft:cave".to_owned(),
            probability: 1.0,
        }];
        let started = starts_around(1, 0, 0, &carvers);
        assert_eq!(started.len(), 17 * 17);
        assert!(started.contains(&(0, -8, -8)));
        assert!(started.contains(&(0, 8, 8)));
    }

    #[test]
    fn a_carver_that_never_starts_starts_nowhere() {
        let carvers = [Carver {
            id: "minecraft:canyon".to_owned(),
            probability: 0.0,
        }];
        assert_eq!(starts_around(430_752_881, 3, 4, &carvers).len(), 0);
    }
}
