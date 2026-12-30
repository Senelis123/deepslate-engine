//! The cave carver's walk: the random path a tunnel takes through a chunk.
//!
//! Read out of the game's own bytecode rather than remembered, because a walk that is nearly right looks exactly
//! like a walk that is wrong: the first two steps carve the same blocks and the difference only shows later.
//! `CARVERS.md` has the same description in prose, with the three assumptions that cost a night of porting.
//!
//! The walk is a loop over steps. Each step moves the point along a yaw and a pitch, wanders both a little, and
//! carves an ellipsoid whose size follows a sine of the step. At the split point a thick tunnel does not fatten:
//! it forks into two thinner tunnels that walk away from it, and the parent stops.

use ds_noise::legacy::LegacyRandom;

use crate::trig;

/// One ellipsoid the walk carves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tunnel {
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
}

/// What a walk does with the ellipsoids it carves.
pub trait WalkSink {
    /// Whether the walk can still reach this chunk, which the game checks before every carve.
    fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool;

    /// Take one ellipsoid.
    fn carve(&mut self, tunnel: &Tunnel);
}

/// Whether a walk that has reached this step can still reach the chunk it is carving.
///
/// The game's own arithmetic: how far the point has wandered from the chunk's middle, against how much of the
/// walk is left plus the tunnel's own reach.
#[must_use]
pub fn can_reach(
    chunk_x: i32,
    chunk_z: i32,
    x: f64,
    z: f64,
    step: i32,
    max_steps: i32,
    thickness: f32,
) -> bool {
    let middle_x = f64::from(chunk_x * 16 + 8);
    let middle_z = f64::from(chunk_z * 16 + 8);
    let dx = x - middle_x;
    let dz = z - middle_z;
    let remaining = f64::from(step - max_steps);
    let reach = f64::from(thickness + 2.0 + 16.0);
    dx.mul_add(dx, dz * dz) - remaining * remaining <= reach * reach
}

/// One tunnel, walked from the step it starts at.
///
/// `thickness` is sampled once, before the walk, and reaches the shape only through the size. `horizontal` and
/// `vertical` are the configuration's radius multipliers, which scale every ellipsoid.
#[allow(clippy::too_many_arguments)]
pub fn create_tunnel(
    seed: i64,
    x0: f64,
    y0: f64,
    z0: f64,
    horizontal: f32,
    vertical: f32,
    thickness: f32,
    yaw0: f32,
    pitch0: f32,
    from_step: i32,
    max_steps: i32,
    sink: &mut impl WalkSink,
) {
    let mut random = LegacyRandom::new(seed);
    let split = max_steps / 2 + random.next_int_bounded(max_steps / 4);
    let steep = random.next_int_bounded(6) == 0;
    let mut wiggle_y = 0.0_f32;
    let mut wiggle_x = 0.0_f32;
    let mut x = x0;
    let mut y = y0;
    let mut z = z0;
    let mut yaw = yaw0;
    let mut pitch = pitch0;
    let mut step = from_step;
    while step < max_steps {
        let size = 1.5
            + f64::from(trig::sin(
                std::f64::consts::PI * f64::from(step) / f64::from(max_steps),
            )) * f64::from(thickness);
        let cos_pitch = trig::cos(f64::from(pitch));
        x += f64::from(trig::cos(f64::from(yaw)) * cos_pitch);
        y += f64::from(trig::sin(f64::from(pitch)));
        z += f64::from(trig::sin(f64::from(yaw)) * cos_pitch);
        pitch *= if steep { 0.92 } else { 0.7 };
        pitch += wiggle_y * 0.1;
        yaw += wiggle_x * 0.1;
        let wobble_y = (random.next_float() - random.next_float()) * random.next_float();
        let wobble_x = (random.next_float() - random.next_float()) * random.next_float();
        wiggle_y = wiggle_y * 0.9 + wobble_y * 2.0;
        wiggle_x = wiggle_x * 0.75 + wobble_x * 4.0;
        if step == split && thickness > 1.0 {
            let left = random.next_float() * 0.5 + 0.5;
            let left_seed = random.next_long();
            create_tunnel(
                left_seed,
                x,
                y,
                z,
                horizontal,
                vertical,
                left,
                yaw - std::f32::consts::FRAC_PI_2,
                pitch / 3.0,
                step,
                max_steps,
                sink,
            );
            let right = random.next_float() * 0.5 + 0.5;
            let right_seed = random.next_long();
            create_tunnel(
                right_seed,
                x,
                y,
                z,
                horizontal,
                vertical,
                right,
                yaw + std::f32::consts::FRAC_PI_2,
                pitch / 3.0,
                step,
                max_steps,
                sink,
            );
            return;
        }
        if random.next_int_bounded(4) == 0 {
            step += 1;
            continue;
        }
        if !sink.reaches(x, z, step, max_steps, thickness) {
            return;
        }
        sink.carve(&Tunnel {
            x,
            y,
            z,
            radius_xz: size * f64::from(horizontal),
            radius_y: size * f64::from(vertical),
        });
        step += 1;
    }
}

/// The four draws a carve makes before its walk starts, in the game's order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarveStart {
    /// Which way the walk sets off.
    pub yaw: f32,
    /// How steeply it sets off.
    pub pitch: f32,
    /// The tunnel's thickness, which the walk's size is built from.
    pub thickness: f32,
    /// How many steps the walk takes.
    pub steps: i32,
    /// The seed of the walk's own random source.
    pub seed: i64,
}

/// The draws a carve makes before its walk, from the carver's own random source.
pub fn carve_start(
    random: &mut LegacyRandom,
    max_steps: i32,
    mut thickness: impl FnMut(&mut LegacyRandom) -> f32,
) -> CarveStart {
    let yaw = random.next_float() * std::f32::consts::TAU;
    let pitch = (random.next_float() - 0.5) / 4.0;
    let thickness = thickness(random);
    let steps = max_steps - random.next_int_bounded(max_steps / 4);
    let seed = random.next_long();
    CarveStart {
        yaw,
        pitch,
        thickness,
        steps,
        seed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        tunnels: Vec<Tunnel>,
    }

    impl WalkSink for Recorder {
        fn reaches(&mut self, x: f64, z: f64, step: i32, max_steps: i32, thickness: f32) -> bool {
            can_reach(0, 0, x, z, step, max_steps, thickness)
        }

        fn carve(&mut self, tunnel: &Tunnel) {
            self.tunnels.push(*tunnel);
        }
    }

    /// The same seed and the same start always carve the same ellipsoids, and the ellipsoids sit along a path
    /// that moves in one direction rather than jittering in place.
    #[test]
    fn the_same_seed_walks_the_same_path() {
        let mut once = Recorder::default();
        create_tunnel(
            42, 8.0, 30.0, 8.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0, 20, &mut once,
        );
        let mut twice = Recorder::default();
        create_tunnel(
            42, 8.0, 30.0, 8.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0, 20, &mut twice,
        );
        assert_eq!(once.tunnels, twice.tunnels);
        assert!(!once.tunnels.is_empty());
    }

    /// The size follows the sine of the step, so the first ellipsoid is the base radius and a later one is larger.
    #[test]
    fn the_ellipsoid_grows_along_the_sine() {
        let mut recorder = Recorder::default();
        create_tunnel(
            42, 8.0, 30.0, 8.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0, 20, &mut recorder,
        );
        let first = recorder.tunnels[0];
        let second = recorder.tunnels[1];
        assert!((first.radius_xz - 1.5).abs() < 1e-9, "{first:?}");
        let expected = 1.5 + f64::from(trig::sin(std::f64::consts::PI / 20.0));
        assert!(
            (second.radius_xz - expected).abs() < 1e-6,
            "{second:?} against {expected}"
        );
        assert!(first.radius_y > 0.0);
    }

    /// A thick tunnel forks at the split point instead of fattening into a room.
    #[test]
    fn a_thick_tunnel_forks() {
        let mut thin = Recorder::default();
        create_tunnel(
            7, 8.0, 30.0, 8.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0, 24, &mut thin,
        );
        let mut thick = Recorder::default();
        create_tunnel(
            7, 8.0, 30.0, 8.0, 1.0, 1.0, 2.0, 0.5, 0.0, 0, 24, &mut thick,
        );
        assert!(
            thick.tunnels.len() > thin.tunnels.len(),
            "a forked walk carves more than a single one: {} against {}",
            thick.tunnels.len(),
            thin.tunnels.len()
        );
    }

    #[test]
    fn a_walk_that_cannot_reach_stops() {
        let mut recorder = Recorder::default();
        create_tunnel(
            42, 8000.0, 30.0, 8000.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0, 20, &mut recorder,
        );
        assert!(recorder.tunnels.is_empty());
        assert!(!can_reach(0, 0, 8000.0, 8000.0, 0, 20, 1.0));
        assert!(can_reach(0, 0, 8.0, 8.0, 0, 20, 1.0));
    }
}
