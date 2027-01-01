//! The little distributions a carver's configuration is written in.
//!
//! A carver file does not hold numbers, it holds distributions: a thickness between zero and three that is
//! likelier in the middle, a height between two anchors, a count biased to the bottom of its range. Each is one
//! or two draws from the carver's random source, and each draw it makes moves every later draw along, so getting
//! a distribution's shape right is as load-bearing as getting the seed right.

use ds_noise::legacy::LegacyRandom;

/// A distribution of floats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloatProvider {
    /// One value, always, and it costs no draw: the game's constant provider never touches the random source,
    /// which is why a config that leaves a field out cannot be treated as a uniform range of one.
    Constant(f32),
    /// Any value in the range, evenly.
    Uniform {
        /// The lowest value.
        min: f32,
        /// The highest value.
        max: f32,
    },
    /// A value in the range, likelier towards the middle, with a flat top of `plateau` wide.
    Trapezoid {
        /// The lowest value.
        min: f32,
        /// The highest value.
        max: f32,
        /// How wide the flat top is.
        plateau: f32,
    },
    /// A value drawn from a normal curve, then clamped into the range. The dripstone cluster's wetness is one.
    ClampedNormal {
        /// The middle of the curve.
        mean: f32,
        /// How wide the curve is.
        deviation: f32,
        /// The lowest value the clamp allows.
        min: f32,
        /// The highest value the clamp allows.
        max: f32,
    },
}

impl FloatProvider {
    /// Read a provider, which the pack writes as a bare number or as a typed object.
    ///
    /// # Errors
    ///
    /// Returns the provider this code cannot read yet.
    pub fn parse(value: &ds_json::Value) -> Result<Self, String> {
        if let Some(number) = value.as_f64() {
            return Ok(FloatProvider::Constant(number as f32));
        }
        let float = |key: &str| -> Result<f32, String> {
            value
                .get(key)
                .and_then(ds_json::Value::as_f64)
                .map(|number| number as f32)
                .ok_or_else(|| format!("a float provider has no {key}"))
        };
        match value
            .get("type")
            .and_then(ds_json::Value::as_str)
            .unwrap_or_default()
        {
            "minecraft:constant" => Ok(FloatProvider::Constant(float("value")?)),
            "minecraft:uniform" => Ok(FloatProvider::Uniform {
                min: float("min_inclusive")?,
                max: float("max_exclusive")?,
            }),
            "minecraft:trapezoid" => Ok(FloatProvider::Trapezoid {
                min: float("min")?,
                max: float("max")?,
                plateau: float("plateau")?,
            }),
            "minecraft:clamped_normal" => Ok(FloatProvider::ClampedNormal {
                mean: float("mean")?,
                deviation: float("deviation")?,
                min: float("min")?,
                max: float("max")?,
            }),
            other => Err(format!("{other} is not a float provider this reads yet")),
        }
    }

    /// Draw a value.
    pub fn sample<R: crate::feature_stage::Draw>(&self, random: &mut R) -> f32 {
        match *self {
            FloatProvider::Constant(value) => value,
            FloatProvider::Uniform { min, max } => min + random.next_float() * (max - min),
            FloatProvider::Trapezoid { min, max, plateau } => {
                let range = max - min;
                let half = (range - plateau) / 2.0;
                let slope = range - half;
                min + random.next_float() * slope + random.next_float() * half
            }
            FloatProvider::ClampedNormal {
                mean,
                deviation,
                min,
                max,
            } => (mean + random.next_gaussian() as f32 * deviation).clamp(min, max),
        }
    }
}

/// A distribution of integers, with both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntProvider {
    /// One value, always, and it costs no draw.
    Constant(i32),
    /// Any value in the range, evenly.
    Uniform {
        /// The lowest value.
        min: i32,
        /// The highest value.
        max: i32,
    },
    /// A value in the range, likelier towards the bottom again: a draw of a draw of a draw.
    VeryBiasedToBottom {
        /// The lowest value.
        min: i32,
        /// The highest value.
        max: i32,
    },
    /// A value in the range, likelier towards the bottom: two draws, the lower of the two.
    BiasedToBottom {
        /// The lowest value.
        min: i32,
        /// The highest value.
        max: i32,
    },
}

impl IntProvider {
    /// Draw a value.
    pub fn sample<R: crate::feature_stage::Draw>(&self, random: &mut R) -> i32 {
        match *self {
            IntProvider::Constant(value) => value,
            IntProvider::Uniform { min, max } => {
                min + random.next_int((max - min + 1) as u32) as i32
            }
            IntProvider::VeryBiasedToBottom { min, max } => {
                let width = max - min + 1;
                let inner = random.next_int(width as u32) as i32;
                let middle = random.next_int((inner + 1) as u32) as i32;
                min + random.next_int((middle + 1) as u32) as i32
            }
            IntProvider::BiasedToBottom { min, max } => {
                let width = max - min + 1;
                let inner = random.next_int(width as u32) as i32;
                min + random.next_int((inner + 1) as u32) as i32
            }
        }
    }
}

/// Where a height sits relative to the world rather than at a fixed level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAnchor {
    /// A fixed height.
    Absolute(i32),
    /// A height counted up from the bottom of the world.
    AboveBottom(i32),
    /// A height counted down from the top of the world.
    BelowTop(i32),
}

/// The two heights a world's blocks live between, which anchors are resolved against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnchorContext {
    /// The lowest block of the world.
    pub min_y: i32,
    /// One past the highest block of the world.
    pub max_y: i32,
}

impl VerticalAnchor {
    /// The block height this anchor names.
    #[must_use]
    pub fn resolve(&self, context: &AnchorContext) -> i32 {
        match *self {
            VerticalAnchor::Absolute(height) => height,
            VerticalAnchor::AboveBottom(offset) => context.min_y + offset,
            // `max_y` is one past the highest block, so the top block is `max_y - 1`: the game's
            // `belowTop(0)` is 319 in a world of 320, not 320.
            VerticalAnchor::BelowTop(offset) => context.max_y - 1 - offset,
        }
    }
}

/// A distribution of heights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeightProvider {
    /// The lowest height.
    pub min: VerticalAnchor,
    /// The highest height.
    pub max: VerticalAnchor,
}

impl HeightProvider {
    /// Draw a height, both ends included.
    pub fn sample(&self, random: &mut LegacyRandom, context: &AnchorContext) -> i32 {
        let min = self.min.resolve(context);
        let max = self.max.resolve(context);
        min + random.next_int_bounded(max - min + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constant costs no draw. The cave's start vertical multiplier is left out of the pack, so it is a
    /// constant of one; reading that as a uniform range of one still returns one, but it eats a draw and every
    /// value after it belongs to a different tunnel.
    #[test]
    fn a_constant_does_not_touch_the_random_source() {
        let mut with_constant = LegacyRandom::new(7);
        let mut without = LegacyRandom::new(7);
        assert_eq!(FloatProvider::Constant(1.0).sample(&mut with_constant), 1.0);
        assert_eq!(with_constant.next_float(), without.next_float());
    }

    #[test]
    fn the_distributions_draw_the_games_values() {
        // The cave's thickness and floor level and the canyon's thickness, then the cave's count, drawn in that
        // order from one legacy source, as the game drew them.
        let thickness = FloatProvider::Trapezoid {
            min: 0.0,
            max: 3.0,
            plateau: 1.0,
        };
        let floor = FloatProvider::Uniform {
            min: -1.0,
            max: -0.4,
        };
        let canyon = FloatProvider::Trapezoid {
            min: 0.0,
            max: 6.0,
            plateau: 2.0,
        };
        let count = IntProvider::BiasedToBottom { min: 0, max: 14 };
        let cases: [(i64, f32, f32, f32, i32); 3] = [
            (1, 1.562_229_5, -0.753_951_55, 2.045_188_7, 4),
            (430_752_881, 1.099_161_4, -0.968_109_37, 1.979_388_6, 5),
            (-952_993_783, 2.205_949_5, -0.561_013_1, 3.789_159_3, 1),
        ];
        for (seed, a, b, c, d) in cases {
            let mut random = LegacyRandom::new(seed);
            assert_eq!(thickness.sample(&mut random), a, "thickness {seed}");
            assert_eq!(floor.sample(&mut random), b, "floor {seed}");
            assert_eq!(canyon.sample(&mut random), c, "canyon {seed}");
            assert_eq!(count.sample(&mut random), d, "count {seed}");
        }
    }

    /// The cave carver's count in 26.4.1 is `very_biased_to_bottom` 0..14, which is a draw of a draw of a draw.
    /// These are the game's own values for seed 42.
    #[test]
    fn the_very_biased_count_draws_the_games_values() {
        let count = IntProvider::VeryBiasedToBottom { min: 0, max: 14 };
        let mut random = LegacyRandom::new(42);
        let mut drawn = Vec::new();
        for _ in 0..8 {
            drawn.push(count.sample(&mut random));
        }
        assert_eq!(drawn, vec![2, 0, 1, 2, 0, 0, 0, 6]);
    }

    #[test]
    fn an_anchor_counts_from_the_world_it_is_resolved_in() {
        let context = AnchorContext {
            min_y: -64,
            max_y: 320,
        };
        assert_eq!(VerticalAnchor::Absolute(10).resolve(&context), 10);
        assert_eq!(VerticalAnchor::AboveBottom(8).resolve(&context), -56);
        // The game's own answer for `belowTop(0)` in a world from -64 to 320, printed by TrapezoidProbe.java.
        assert_eq!(VerticalAnchor::BelowTop(0).resolve(&context), 319);
    }

    #[test]
    fn a_height_provider_stays_between_its_anchors() {
        let provider = HeightProvider {
            min: VerticalAnchor::AboveBottom(8),
            max: VerticalAnchor::Absolute(180),
        };
        let context = AnchorContext {
            min_y: -64,
            max_y: 320,
        };
        let mut random = LegacyRandom::new(7);
        for _ in 0..64 {
            let height = provider.sample(&mut random, &context);
            assert!((-56..=180).contains(&height), "{height}");
        }
    }
    /// The clamped normal against the game: the dripstone cluster's wetness field, five draws from
    /// `LegacyRandomSource(12345L)` with mean 0.1, deviation 0.3, clamped to 0.1..0.9, taken from the running
    /// 26.4.1 server jar. Two of the five land below the floor and come back as the floor itself.
    #[test]
    fn the_clamped_normal_is_the_games() {
        let wetness = FloatProvider::ClampedNormal {
            mean: 0.1,
            deviation: 0.3,
            min: 0.1,
            max: 0.9,
        };
        let expected = [
            0x3dcc_cccd_u32,
            0x3e8d_9575,
            0x3ec4_efb9,
            0x3dcc_cccd,
            0x3dcc_cccd,
        ];
        let mut random = LegacyRandom::new(12_345);
        for (draw, bits) in expected.into_iter().enumerate() {
            assert_eq!(
                wetness.sample(&mut random).to_bits(),
                bits,
                "wetness draw {draw}"
            );
        }
    }
}
