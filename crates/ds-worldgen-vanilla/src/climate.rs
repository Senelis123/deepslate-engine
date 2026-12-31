//! The biome source's climate: six axes, a list of parameter points, and the distance that picks one.
//!
//! A biome is not chosen by a name or a coordinate: it is chosen by six numbers sampled from the world's climate
//! noises - temperature, humidity, continentalness, erosion, depth and weirdness - and by which of the pack's
//! parameter points is nearest to that sextet. Everything here is integer, because the game quantizes each axis
//! to a ten-thousandth before comparing, and comparing quantized values is what makes the choice reproducible.
//!
//! The distance is not a plain Euclidean distance. Each parameter is a range, and a target inside the range costs
//! nothing; a target outside costs how far outside it is. A point's offset then adds a deliberate bias, squared,
//! which is how the pack makes one biome win over another where their ranges overlap.

use crate::NoiseSet;
use crate::compile::{Node, eval};

/// The scale the game quantizes climate coordinates by, in single precision.
pub const QUANTIZATION: f32 = 10_000.0;

/// Quantize a climate coordinate the way the game does: multiply in single precision, then truncate.
#[must_use]
pub fn quantize(value: f32) -> i64 {
    (value * QUANTIZATION) as i64
}

/// A range on one climate axis, in quantized units.
///
/// The lower end is included and the upper end is not, which is the game's own arrangement and is not obvious
/// from the pack: a range written `min: -0.45, max: -0.1` becomes `-4500..-1000`, and a target at exactly
/// `-1000` costs one while a target at `-4500` costs nothing. A single number becomes a range whose ends are
/// equal, which then costs one at its own value - the game does that too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameter {
    /// The lowest value that costs nothing.
    pub min: i64,
    /// The highest value that costs nothing.
    pub max: i64,
}

impl Parameter {
    /// A range from two quantized ends.
    #[must_use]
    pub fn new(min: i64, max: i64) -> Self {
        Parameter { min, max }
    }

    /// How far a value sits outside the range, which is zero inside it.
    ///
    /// The upper side costs one more than the difference, because the upper end is excluded.
    #[must_use]
    pub fn distance(&self, value: i64) -> i64 {
        let above = value.wrapping_sub(self.max).wrapping_add(1);
        let below = self.min.wrapping_sub(value);
        if above > 0 {
            above
        } else if below > 0 {
            below
        } else {
            0
        }
    }
}

/// The six climate coordinates at a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TargetPoint {
    pub temperature: i64,
    pub humidity: i64,
    pub continentalness: i64,
    pub erosion: i64,
    pub depth: i64,
    pub weirdness: i64,
}

impl TargetPoint {
    /// A target from six quantized coordinates.
    #[must_use]
    pub fn new(
        temperature: i64,
        humidity: i64,
        continentalness: i64,
        erosion: i64,
        depth: i64,
        weirdness: i64,
    ) -> Self {
        TargetPoint {
            temperature,
            humidity,
            continentalness,
            erosion,
            depth,
            weirdness,
        }
    }
}

/// One entry of the pack's parameter list: a range on each axis, and the bias that breaks its ties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParameterPoint {
    pub temperature: Parameter,
    pub humidity: Parameter,
    pub continentalness: Parameter,
    pub erosion: Parameter,
    pub depth: Parameter,
    pub weirdness: Parameter,
    pub offset: i64,
}

fn square(value: i64) -> i64 {
    value.wrapping_mul(value)
}

impl ParameterPoint {
    /// How badly this point fits a target, lower being better.
    ///
    /// Each axis contributes the square of its distance, and the point's own offset is squared and added, which
    /// is the part that is not a distance at all: it is the pack saying "prefer this one" or "avoid it".
    #[must_use]
    pub fn fitness(&self, target: &TargetPoint) -> i64 {
        let mut sum = 0_i64;
        sum = sum.wrapping_add(square(self.temperature.distance(target.temperature)));
        sum = sum.wrapping_add(square(self.humidity.distance(target.humidity)));
        sum = sum.wrapping_add(square(
            self.continentalness.distance(target.continentalness),
        ));
        sum = sum.wrapping_add(square(self.erosion.distance(target.erosion)));
        sum = sum.wrapping_add(square(self.depth.distance(target.depth)));
        sum = sum.wrapping_add(square(self.weirdness.distance(target.weirdness)));
        sum.wrapping_add(square(self.offset))
    }
}

/// The nearest point to a target, by fitness, taking the first of any equals.
///
/// The game indexes its list in a tree and searches that, which visits the points in a different order from the
/// list itself. Ties are therefore not guaranteed to agree with this scan; the scan is here to be compared
/// against the tree, not to replace it.
#[must_use]
pub fn find_brute_force(points: &[ParameterPoint], target: &TargetPoint) -> Option<usize> {
    let mut best = None;
    let mut best_fitness = i64::MAX;
    for (index, point) in points.iter().enumerate() {
        let fitness = point.fitness(target);
        if fitness < best_fitness {
            best_fitness = fitness;
            best = Some(index);
        }
    }
    best
}

/// One entry of a dumped parameter list: a biome and the ranges that choose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomeEntry {
    /// The biome's id, as the game names it.
    pub biome: String,
    /// The point that decides it.
    pub point: ParameterPoint,
}

/// Read a parameter list dumped by `tools/parity/BiomeParameters.java`.
///
/// The dump is game data and is generated from the server jar, so it is read from a path the caller supplies and
/// never shipped with this engine.
pub fn load_parameter_list(path: &std::path::Path) -> Result<Vec<BiomeEntry>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let document = ds_json::parse(&text).map_err(|error| format!("{error:?}"))?;
    let points = document
        .get("points")
        .and_then(ds_json::Value::as_array)
        .ok_or_else(|| "the dump has no points".to_owned())?;
    let mut entries = Vec::with_capacity(points.len());
    for point in points {
        let biome = point
            .get("biome")
            .and_then(ds_json::Value::as_str)
            .ok_or_else(|| "a point has no biome".to_owned())?
            .to_owned();
        let range = |key: &str| -> Result<Parameter, String> {
            let pair = point
                .get(key)
                .and_then(ds_json::Value::as_array)
                .ok_or_else(|| format!("a point has no {key}"))?;
            if pair.len() != 2 {
                return Err(format!("{key} is not a pair"));
            }
            let low = pair[0]
                .as_f64()
                .ok_or_else(|| format!("{key} has no min"))? as i64;
            let high = pair[1]
                .as_f64()
                .ok_or_else(|| format!("{key} has no max"))? as i64;
            Ok(Parameter::new(low, high))
        };
        let offset = point
            .get("offset")
            .and_then(ds_json::Value::as_f64)
            .ok_or_else(|| "a point has no offset".to_owned())? as i64;
        entries.push(BiomeEntry {
            biome,
            point: ParameterPoint {
                temperature: range("temperature")?,
                humidity: range("humidity")?,
                continentalness: range("continentalness")?,
                erosion: range("erosion")?,
                depth: range("depth")?,
                weirdness: range("weirdness")?,
                offset,
            },
        });
    }
    Ok(entries)
}

/// The six climate axes at a position, quantized the way the game compares them.
///
/// The coordinates are the ones the density functions take, which is block space: the noise nodes divide by four
/// themselves, so sampling at a cell corner answers the same as the game's own sample at that cell's quart
/// coordinate.
#[must_use]
pub fn sample(axes: &[Node; 6], x: f64, y: f64, z: f64, noises: &NoiseSet) -> TargetPoint {
    let mut values = [0_i64; 6];
    for (index, axis) in axes.iter().enumerate() {
        values[index] = quantize(eval(axis, x, y, z, noises) as f32);
    }
    TargetPoint::new(
        values[0], values[1], values[2], values[3], values[4], values[5],
    )
}

/// The biome nearest a target, by the game's fitness.
#[must_use]
pub fn nearest_biome<'a>(
    entries: &'a [BiomeEntry],
    target: &TargetPoint,
) -> Option<&'a BiomeEntry> {
    let mut best: Option<&BiomeEntry> = None;
    let mut best_fitness = i64::MAX;
    for entry in entries {
        let fitness = entry.point.fitness(target);
        if fitness < best_fitness {
            best_fitness = fitness;
            best = Some(entry);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parameter_costs_nothing_inside_its_range() {
        // The numbers are the game's own for the range written `min: -0.45, max: -0.1`.
        let parameter = Parameter::new(-4500, -1000);
        assert_eq!(parameter.distance(-4500), 0);
        assert_eq!(parameter.distance(-4499), 0);
        assert_eq!(parameter.distance(-1001), 0);
        assert_eq!(parameter.distance(-2000), 0);
    }

    #[test]
    fn a_parameter_costs_one_at_its_excluded_end() {
        let parameter = Parameter::new(-4500, -1000);
        assert_eq!(parameter.distance(-1000), 1);
        assert_eq!(parameter.distance(-999), 2);
        assert_eq!(parameter.distance(0), 1001);
        assert_eq!(parameter.distance(-4501), 1);
        assert_eq!(parameter.distance(-5000), 500);
    }

    #[test]
    fn a_single_value_range_costs_one_at_itself() {
        // `Climate.Parameter.point(-0.45)` in the game: a range whose ends are equal, which costs one at its own
        // value and two one above it. Measured, not reasoned.
        let parameter = Parameter::new(-4500, -4500);
        assert_eq!(parameter.distance(-4500), 1);
        assert_eq!(parameter.distance(-4499), 2);
        assert_eq!(parameter.distance(-4501), 1);
    }

    #[test]
    fn quantizing_truncates_toward_zero() {
        assert_eq!(quantize(0.5), 5000);
        assert_eq!(quantize(-0.5), -5000);
        assert_eq!(quantize(0.00005), 0);
    }

    #[test]
    fn fitness_is_the_squared_distance_of_every_axis() {
        let point = ParameterPoint {
            temperature: Parameter::new(0, 0),
            humidity: Parameter::new(0, 0),
            continentalness: Parameter::new(0, 0),
            erosion: Parameter::new(0, 0),
            depth: Parameter::new(0, 0),
            weirdness: Parameter::new(0, 0),
            offset: 0,
        };
        let target = TargetPoint::new(3, 4, 0, 0, 0, 0);
        // The four axes the target sits on at zero still cost one each, because a range with equal ends excludes
        // its upper end: 4 squared for temperature, 5 for humidity, and four ones.
        assert_eq!(point.fitness(&target), 16 + 25 + 4);
    }

    #[test]
    fn the_offset_is_squared_not_added() {
        let point = ParameterPoint {
            temperature: Parameter::new(0, 0),
            humidity: Parameter::new(0, 0),
            continentalness: Parameter::new(0, 0),
            erosion: Parameter::new(0, 0),
            depth: Parameter::new(0, 0),
            weirdness: Parameter::new(0, 0),
            offset: 5,
        };
        // The offset squared, plus one for each of the six axes at zero.
        assert_eq!(point.fitness(&TargetPoint::default()), 25 + 6);
    }

    #[test]
    fn the_nearest_point_is_the_one_with_the_lowest_fitness() {
        let points = [
            ParameterPoint {
                temperature: Parameter::new(0, 0),
                humidity: Parameter::new(0, 0),
                continentalness: Parameter::new(0, 0),
                erosion: Parameter::new(0, 0),
                depth: Parameter::new(0, 0),
                weirdness: Parameter::new(0, 0),
                offset: 0,
            },
            ParameterPoint {
                temperature: Parameter::new(100, 100),
                humidity: Parameter::new(0, 0),
                continentalness: Parameter::new(0, 0),
                erosion: Parameter::new(0, 0),
                depth: Parameter::new(0, 0),
                weirdness: Parameter::new(0, 0),
                offset: 0,
            },
        ];
        let target = TargetPoint::new(90, 0, 0, 0, 0, 0);
        assert_eq!(find_brute_force(&points, &target), Some(1));
    }
}
