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

#[cfg(test)]
mod tests {
    use super::*;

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
