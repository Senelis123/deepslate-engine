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

use crate::provider::{FloatProvider, HeightProvider, IntProvider, VerticalAnchor};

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

/// One carver's configuration, as the pack writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarverConfig {
    /// How often this carver starts in a chunk.
    pub probability: f32,
    /// How many carves it makes when it starts.
    pub count: IntProvider,
    /// Where a carve may start vertically.
    pub y: HeightProvider,
    /// The tunnel's thickness.
    pub thickness: FloatProvider,
    /// Whether the weird thickness rule applies.
    pub weird_thickness_bias: bool,
    /// The horizontal radius multiplier.
    pub horizontal: FloatProvider,
    /// The vertical radius multiplier.
    pub vertical: FloatProvider,
    /// The start vertical radius multiplier, which the pack may leave out, in which case it is one.
    pub start_vertical: FloatProvider,
    /// How far above the floor a tunnel stops.
    pub floor: FloatProvider,
    /// The room vertical radius multiplier.
    pub room_vertical: FloatProvider,
}

fn number(value: &ds_json::Value, name: &str) -> Result<f64, String> {
    value
        .get(name)
        .and_then(ds_json::Value::as_f64)
        .ok_or_else(|| format!("{name} is not a number"))
}

fn integer(value: &ds_json::Value, name: &str) -> Result<i32, String> {
    value
        .get(name)
        .and_then(ds_json::Value::as_i64)
        .map(|n| n as i32)
        .ok_or_else(|| format!("{name} is not a number"))
}

/// Read a float provider.
pub fn parse_float_provider(value: &ds_json::Value) -> Result<FloatProvider, String> {
    // A bare number is the constant provider written the short way, which is how the canyon's y-scale appears in
    // the pack.
    if let Some(number) = value.as_f64() {
        #[allow(clippy::cast_possible_truncation)]
        return Ok(FloatProvider::Constant(number as f32));
    }
    let kind = value
        .get("type")
        .and_then(ds_json::Value::as_str)
        .ok_or_else(|| "a float provider has no type".to_owned())?;
    match kind {
        "minecraft:constant" => Ok(FloatProvider::Constant(number(value, "value")? as f32)),
        "minecraft:uniform" => Ok(FloatProvider::Uniform {
            min: number(value, "min_inclusive")? as f32,
            max: number(value, "max_exclusive")? as f32,
        }),
        "minecraft:trapezoid" => Ok(FloatProvider::Trapezoid {
            min: number(value, "min")? as f32,
            max: number(value, "max")? as f32,
            plateau: number(value, "plateau")? as f32,
        }),
        other => Err(format!("{other} is a float provider this does not read")),
    }
}

/// Read an integer provider.
pub fn parse_int_provider(value: &ds_json::Value) -> Result<IntProvider, String> {
    let kind = value
        .get("type")
        .and_then(ds_json::Value::as_str)
        .ok_or_else(|| "an int provider has no type".to_owned())?;
    let min = integer(value, "min_inclusive")?;
    let max = integer(value, "max_inclusive")?;
    match kind {
        "minecraft:uniform" => Ok(IntProvider::Uniform { min, max }),
        "minecraft:biased_to_bottom" => Ok(IntProvider::BiasedToBottom { min, max }),
        "minecraft:very_biased_to_bottom" => Ok(IntProvider::VeryBiasedToBottom { min, max }),
        other => Err(format!("{other} is an int provider this does not read")),
    }
}

fn parse_anchor(value: &ds_json::Value) -> Result<VerticalAnchor, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "an anchor is not an object".to_owned())?;
    let (kind, body) = object
        .iter()
        .next()
        .ok_or_else(|| "an anchor names no kind".to_owned())?;
    let height = body
        .as_i64()
        .ok_or_else(|| format!("{kind} is not a number"))? as i32;
    match kind.as_str() {
        "absolute" => Ok(VerticalAnchor::Absolute(height)),
        "above_bottom" => Ok(VerticalAnchor::AboveBottom(height)),
        "below_top" => Ok(VerticalAnchor::BelowTop(height)),
        other => Err(format!("{other} is not an anchor")),
    }
}

/// Read a height provider, which the pack writes as a uniform range of anchors.
pub fn parse_height_provider(value: &ds_json::Value) -> Result<HeightProvider, String> {
    let min = value
        .get("min_inclusive")
        .ok_or_else(|| "a height provider has no minimum".to_owned())?;
    let max = value
        .get("max_inclusive")
        .ok_or_else(|| "a height provider has no maximum".to_owned())?;
    Ok(HeightProvider {
        min: parse_anchor(min)?,
        max: parse_anchor(max)?,
    })
}

/// Read one carver's configuration.
pub fn parse_config(value: &ds_json::Value) -> Result<CarverConfig, String> {
    let field = |name: &str| {
        value
            .get(name)
            .ok_or_else(|| format!("a carver has no {name}"))
    };
    let one = FloatProvider::Constant(1.0);
    Ok(CarverConfig {
        probability: number(value, "probability")? as f32,
        count: parse_int_provider(field("count")?)?,
        y: parse_height_provider(field("y")?)?,
        thickness: parse_float_provider(field("thickness")?)?,
        weird_thickness_bias: value
            .get("weird_thickness_bias")
            .and_then(ds_json::Value::as_bool)
            .unwrap_or(false),
        horizontal: parse_float_provider(field("horizontal_radius_multiplier")?)?,
        vertical: parse_float_provider(field("vertical_radius_multiplier")?)?,
        start_vertical: match value.get("start_vertical_radius_multiplier") {
            Some(provider) => parse_float_provider(provider)?,
            None => one,
        },
        floor: parse_float_provider(field("floor_level")?)?,
        room_vertical: parse_float_provider(field("room_vertical_radius_multiplier")?)?,
    })
}

/// Read a canyon's configuration from the pack.
///
/// The canyon's shape is nested under `shape` and its fields are the jar's own `Shape` record: a distance factor,
/// a thickness, the width smoothness as a plain integer, a horizontal radius factor, the two vertical radius
/// factors as constants, and the y-scale.
pub fn parse_canyon_config(value: &ds_json::Value) -> Result<crate::canyon::CanyonConfig, String> {
    let field = |name: &str| {
        value
            .get(name)
            .ok_or_else(|| format!("a canyon has no {name}"))
    };
    let shape = field("shape")?;
    let shape_field = |name: &str| {
        shape
            .get(name)
            .ok_or_else(|| format!("a canyon's shape has no {name}"))
    };
    let constant = |name: &str| -> Result<f32, String> {
        shape_field(name)?
            .as_f64()
            .map(|number| number as f32)
            .ok_or_else(|| format!("a canyon's shape has a {name} that is not a number"))
    };
    let smoothness = shape_field("width_smoothness")?
        .as_f64()
        .ok_or_else(|| "a canyon's width smoothness is not a number".to_owned())?;
    Ok(crate::canyon::CanyonConfig {
        height: parse_height_provider(field("y")?)?,
        vertical_rotation: parse_float_provider(field("vertical_rotation")?)?,
        shape: crate::canyon::CanyonShape {
            distance_factor: parse_float_provider(shape_field("distance_factor")?)?,
            thickness: parse_float_provider(shape_field("thickness")?)?,
            #[allow(clippy::cast_possible_truncation)]
            width_smoothness: smoothness as i32,
            horizontal_radius_factor: parse_float_provider(shape_field(
                "horizontal_radius_factor",
            )?)?,
            vertical_radius_center_factor: constant("vertical_radius_center_factor")?,
            vertical_radius_default_factor: constant("vertical_radius_default_factor")?,
            y_scale: parse_float_provider(shape_field("y_scale")?)?,
        },
    })
}

/// The carvers a biome lists, in the order it lists them, which is the order the seed depends on.
pub fn parse_biome_carvers(value: &ds_json::Value) -> Result<Vec<String>, String> {
    let items = value
        .get("carvers")
        .and_then(ds_json::Value::as_array)
        .ok_or_else(|| "a biome has no carvers".to_owned())?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "a carver list holds something that is not a string".to_owned())
        })
        .collect()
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

    /// The cave carver's configuration as the pack writes it, with the fields that matter.
    #[test]
    fn a_biome_lists_its_carvers_in_order() {
        let text = r#"{"carvers":["minecraft:cave","minecraft:cave_extra_underground","minecraft:canyon"]}"#;
        let carvers =
            parse_biome_carvers(&ds_json::parse(text).expect("valid json")).expect("a list");
        assert_eq!(
            carvers,
            vec![
                "minecraft:cave".to_owned(),
                "minecraft:cave_extra_underground".to_owned(),
                "minecraft:canyon".to_owned()
            ]
        );
    }

    #[test]
    fn the_cave_carver_config_reads() {
        let text = r#"{"type":"minecraft:cave","count":{"type":"minecraft:very_biased_to_bottom","max_inclusive":14,"min_inclusive":0},"floor_level":{"type":"minecraft:uniform","max_exclusive":-0.4,"min_inclusive":-1.0},"horizontal_radius_multiplier":{"type":"minecraft:uniform","max_exclusive":1.4,"min_inclusive":0.7},"probability":0.15,"room_vertical_radius_multiplier":{"type":"minecraft:uniform","max_exclusive":0.9,"min_inclusive":0.1},"thickness":{"type":"minecraft:trapezoid","max":3.0,"min":0.0,"plateau":1.0},"vertical_radius_multiplier":{"type":"minecraft:uniform","max_exclusive":1.3,"min_inclusive":0.8},"weird_thickness_bias":true,"y":{"type":"minecraft:uniform","max_inclusive":{"absolute":180},"min_inclusive":{"above_bottom":8}}}"#;
        let config = parse_config(&ds_json::parse(text).expect("valid json")).expect("a config");
        assert!((config.probability - 0.15).abs() < 1e-6);
        assert_eq!(
            config.count,
            IntProvider::VeryBiasedToBottom { min: 0, max: 14 }
        );
        assert!(config.weird_thickness_bias);
        assert_eq!(
            config.start_vertical,
            FloatProvider::Constant(1.0),
            "the pack leaves it out, so it is one, and being a constant it costs no draw"
        );
        assert_eq!(config.y.min, VerticalAnchor::AboveBottom(8));
        assert_eq!(config.y.max, VerticalAnchor::Absolute(180));
        assert_eq!(
            config.thickness,
            FloatProvider::Trapezoid {
                min: 0.0,
                max: 3.0,
                plateau: 1.0,
            }
        );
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
