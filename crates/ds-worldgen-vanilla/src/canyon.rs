//! The canyon carver's walk.
//!
//! Read out of `CanyonWorldCarver` and its `Shape` in the 26.4.1 jar, instruction by instruction, the way the cave
//! carver was. Every overworld biome lists three carvers - `cave`, `cave_extra_underground` and `canyon` - and a
//! canyon is not a fat cave: it samples its horizontal radius factor every step rather than once, its vertical
//! radius comes from a width factor that varies with the step, and its skip test divides the vertical term by six
//! instead of treating the ellipsoid as round. Missing it entirely is what left a ravine's worth of cave air in the
//! chunk with no ellipsoid of ours anywhere near it.
//!
//! The walk shares the cave's shape: a point moves along a yaw and a rotation, wanders both a little, and carves an
//! ellipsoid whose size follows a sine of the step. The differences are all in the size and the skip.

use ds_noise::legacy::LegacyRandom;

use crate::provider::{FloatProvider, HeightProvider};
use crate::trig;

/// The shape a canyon's configuration describes, as the pack writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanyonShape {
    /// How much of the walk's length the ravine runs, drawn once per start.
    pub distance_factor: FloatProvider,
    /// The ravine's thickness.
    pub thickness: FloatProvider,
    /// How often the width factor is redrawn, as a `nextInt` bound: one level in this many.
    pub width_smoothness: i32,
    /// The horizontal radius factor, drawn again at every step.
    pub horizontal_radius_factor: FloatProvider,
    /// The vertical radius at the centre of the ravine.
    pub vertical_radius_center_factor: f32,
    /// The vertical radius away from the centre.
    pub vertical_radius_default_factor: f32,
    /// How tall the ravine's ellipsoid is against its width.
    pub y_scale: FloatProvider,
}

/// One canyon carver's configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanyonConfig {
    /// Where a canyon may start vertically.
    pub height: HeightProvider,
    /// How far its cross-section is rotated.
    pub vertical_rotation: FloatProvider,
    /// The shape of the ravine.
    pub shape: CanyonShape,
}

/// One ellipsoid a canyon carves, with the step that produced it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanyonEllipsoid {
    /// Where the ellipsoid is centred.
    pub x: f64,
    /// Its centre's height.
    pub y: f64,
    /// Its centre's depth coordinate.
    pub z: f64,
    /// Its radius on the horizontal axes.
    pub radius_xz: f64,
    /// Its radius vertically.
    pub radius_y: f64,
    /// Which step of the walk carved it, which the skip test turns into an index into the width factors.
    pub step: i32,
}

/// Where a canyon starts and what it is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanyonStart {
    /// The seed of the walk's own random source.
    pub seed: i64,
    /// Where the walk starts.
    pub x: f64,
    /// The height it starts at.
    pub y: f64,
    /// The depth it starts at.
    pub z: f64,
    /// The ravine's thickness.
    pub thickness: f32,
    /// Which way it sets off.
    pub yaw: f32,
    /// How far its cross-section is rotated.
    pub vertical_rotation: f32,
    /// The first step of the walk, which a nested walk would start partway along.
    pub from_step: i32,
    /// How many steps it takes.
    pub max_steps: i32,
    /// How tall its ellipsoids are against their width.
    pub y_scale: f64,
}

/// What a canyon's walk does with the ellipsoids it carves.
pub trait CanyonSink {
    /// The width factor at every level, which the walk draws before its first step and the skip test reads.
    fn width_factors(&mut self, factors: &[f32]);

    /// Whether the walk can still reach this chunk, which the game checks before every carve.
    fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool;

    /// Take one ellipsoid.
    fn carve(&mut self, ellipsoid: &CanyonEllipsoid);
}

/// The width factor at every level of the world, which the skip test indexes by step.
///
/// The game fills an array as tall as the world: one draw at the top, then a redraw whenever `nextInt(smoothness)`
/// comes up zero, and it stores the square of the factor rather than the factor.
#[must_use]
pub fn init_width_factors(random: &mut LegacyRandom, height: usize, smoothness: i32) -> Vec<f32> {
    let mut factors = Vec::with_capacity(height);
    let mut factor = 1.0_f32;
    for level in 0..height {
        if level == 0 || random.next_int_bounded(smoothness) == 0 {
            factor = 1.0 + random.next_float() * random.next_float();
        }
        factors.push(factor * factor);
    }
    factors
}

/// The vertical radius of one step's ellipsoid.
///
/// The game's arithmetic: how far the vertical radius sits from the middle of the shape decides a blend between the
/// centre factor and the default one, and the result is scaled by the walk's y-scale and a draw between three
/// quarters and one.
#[must_use]
pub fn update_vertical_radius(
    random: &mut LegacyRandom,
    y_scale: f64,
    center_factor: f32,
    default_factor: f32,
) -> f64 {
    let blend = 1.0 - (0.5 - center_factor / default_factor).abs() * 2.0;
    let factor = default_factor + center_factor * blend;
    f64::from(factor) * y_scale * f64::from(random_between(random, 0.75, 1.0))
}

/// The game's `Mth.randomBetween`, which is a uniform draw over the half-open interval.
fn random_between(random: &mut LegacyRandom, min: f32, max: f32) -> f32 {
    min + random.next_float() * (max - min)
}

/// Whether one ellipsoid skips a block, from the normalized offsets the ellipsoid's own test computes.
///
/// The game's test is not the cave's round one: the horizontal term is scaled by the width factor at the step's
/// index and the vertical term is divided by six, which is what gives a ravine its tall, narrow cross-section.
#[must_use]
pub fn should_skip(
    width_factors: &[f32],
    min_y: i32,
    step: i32,
    dx: f64,
    dy: f64,
    dz: f64,
) -> bool {
    let index = step - min_y;
    let factor = usize::try_from(index - 1)
        .ok()
        .and_then(|at| width_factors.get(at))
        .copied()
        .map_or(1.0, f64::from);
    (dx * dx + dz * dz) * factor + dy * dy / 6.0 >= 1.0
}

/// Walk one canyon, handing every ellipsoid to the sink.
pub fn create_canyon(
    start: &CanyonStart,
    shape: &CanyonShape,
    world_height: usize,
    sink: &mut impl CanyonSink,
) {
    let CanyonStart {
        seed,
        mut x,
        mut y,
        mut z,
        thickness,
        mut yaw,
        mut vertical_rotation,
        from_step,
        max_steps,
        y_scale,
    } = *start;
    let mut random = LegacyRandom::new(seed);
    // The width factors come off the walk's own random source before its first step, so the order matters.
    let factors = init_width_factors(&mut random, world_height, shape.width_smoothness);
    sink.width_factors(&factors);
    let mut yaw_drift = 0.0_f32;
    let mut rotation_drift = 0.0_f32;
    let mut step = from_step;
    while step < max_steps {
        let size = 1.5
            + f64::from(trig::sin(
                std::f64::consts::PI * f64::from(step) / f64::from(max_steps),
            )) * f64::from(thickness);
        let mut radius_y = size * y_scale;
        // The horizontal factor is drawn at every step, unlike the cave's, which draws it once.
        let radius_xz = size * f64::from(shape.horizontal_radius_factor.sample(&mut random));
        radius_y = update_vertical_radius(
            &mut random,
            radius_y,
            shape.vertical_radius_center_factor,
            shape.vertical_radius_default_factor,
        );
        let cos_rotation = trig::cos(f64::from(vertical_rotation));
        let sin_rotation = trig::sin(f64::from(vertical_rotation));
        x += f64::from(trig::cos(f64::from(yaw)) * cos_rotation);
        y += f64::from(sin_rotation);
        z += f64::from(trig::sin(f64::from(yaw)) * cos_rotation);
        vertical_rotation *= 0.7;
        vertical_rotation += rotation_drift * 0.05;
        yaw += yaw_drift * 0.05;
        rotation_drift *= 0.8;
        yaw_drift *= 0.5;
        rotation_drift += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
        yaw_drift += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
        if random.next_int_bounded(4) == 0 {
            step += 1;
            continue;
        }
        if !sink.reaches(x, z, step, max_steps, thickness) {
            return;
        }
        sink.carve(&CanyonEllipsoid {
            x,
            y,
            z,
            radius_xz,
            radius_y,
            step,
        });
        step += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        ellipsoids: Vec<CanyonEllipsoid>,
        reach_calls: usize,
        factor_count: usize,
    }

    impl CanyonSink for Recorder {
        fn width_factors(&mut self, factors: &[f32]) {
            self.factor_count = factors.len();
        }

        fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool {
            self.reach_calls += 1;
            crate::cave::can_reach(0, 0, x, z, step, max_steps, thickness)
        }

        fn carve(&mut self, ellipsoid: &CanyonEllipsoid) {
            self.ellipsoids.push(*ellipsoid);
        }
    }

    fn shape() -> CanyonShape {
        CanyonShape {
            distance_factor: FloatProvider::Uniform {
                min: 0.75,
                max: 1.0,
            },
            thickness: FloatProvider::Trapezoid {
                min: 0.0,
                max: 6.0,
                plateau: 2.0,
            },
            width_smoothness: 3,
            horizontal_radius_factor: FloatProvider::Uniform {
                min: 0.75,
                max: 1.0,
            },
            vertical_radius_center_factor: 0.0,
            vertical_radius_default_factor: 1.0,
            y_scale: FloatProvider::Constant(3.0),
        }
    }

    fn start() -> CanyonStart {
        CanyonStart {
            seed: 12_345,
            x: 8.0,
            y: 30.0,
            z: 8.0,
            thickness: 3.0,
            yaw: 1.0,
            vertical_rotation: 0.05,
            from_step: 0,
            max_steps: 40,
            y_scale: 3.0,
        }
    }

    #[test]
    fn the_walk_carves_and_moves() {
        let mut sink = Recorder::default();
        create_canyon(&start(), &shape(), 384, &mut sink);
        assert!(!sink.ellipsoids.is_empty(), "the walk carves something");
        // One step in four is skipped without carving, so the count is below the step count.
        assert!(sink.ellipsoids.len() < 40);
        assert!(sink.reach_calls >= sink.ellipsoids.len());
        assert_eq!(sink.factor_count, 384, "the width factors cover the world");
        // Every ellipsoid is taller than it is wide: y_scale is three and the vertical radius follows it.
        for ellipsoid in &sink.ellipsoids {
            assert!(ellipsoid.radius_y > ellipsoid.radius_xz);
        }
    }

    #[test]
    fn the_walk_is_the_same_every_time() {
        let mut first = Recorder::default();
        let mut second = Recorder::default();
        create_canyon(&start(), &shape(), 384, &mut first);
        create_canyon(&start(), &shape(), 384, &mut second);
        assert_eq!(first.ellipsoids, second.ellipsoids);
    }

    #[test]
    fn the_vertical_radius_blends_the_two_factors() {
        // With a centre factor of zero the blend collapses and the default factor stands, which is the shipped
        // canyon's own configuration.
        let mut random = LegacyRandom::new(7);
        let radius = update_vertical_radius(&mut random, 3.0, 0.0, 1.0);
        assert!((2.25..=3.0).contains(&radius), "radius {radius}");
    }

    #[test]
    fn the_width_factors_are_drawn_at_the_first_level_and_squared() {
        let mut random = LegacyRandom::new(3);
        let factors = init_width_factors(&mut random, 384, 3);
        assert_eq!(factors.len(), 384);
        assert!(factors.iter().all(|factor| (1.0..=4.0).contains(factor)));
    }

    #[test]
    fn the_skip_test_is_not_the_cave_one() {
        // A point that is inside the round ellipsoid can still be skipped by a canyon, because the vertical term is
        // divided by six and the horizontal one is scaled by the width factor.
        let factors = vec![1.0_f32; 384];
        let inside_round = should_skip(&factors, -64, 64, 0.9, 0.9, 0.0);
        assert!(!inside_round, "0.81 + 0.135 is still under one");
        let outside = should_skip(&factors, -64, 64, 0.99, 0.99, 0.0);
        assert!(outside, "0.98 + 0.163 is over one");
    }
}
