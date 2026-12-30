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

/// Where a tunnel starts and what it is made of.
///
/// `thickness` is sampled once, before the walk, and reaches the shape only through the size. `horizontal` and
/// `vertical` are the configuration's radius multipliers, which scale every ellipsoid.
#[derive(Debug, Clone, Copy)]
pub struct TunnelStart {
    /// The seed of the walk's own random source.
    pub seed: i64,
    /// Where the walk starts.
    pub x: f64,
    /// The height it starts at.
    pub y: f64,
    /// The depth it starts at.
    pub z: f64,
    /// The configuration's horizontal radius multiplier.
    pub horizontal: f32,
    /// The configuration's vertical radius multiplier.
    pub vertical: f32,
    /// The configuration's start vertical radius multiplier, which the game scales the vertical radius by as
    /// well. A port that leaves it out carves a tunnel of the right width and the wrong height.
    pub start_vertical: f32,
    /// The tunnel's thickness.
    pub thickness: f32,
    /// Which way it sets off.
    pub yaw: f32,
    /// How steeply it sets off.
    pub pitch: f32,
    /// The step it starts at, which is not zero for a child tunnel.
    pub from_step: i32,
    /// The step it stops at.
    pub max_steps: i32,
}

/// Walk one tunnel from the step it starts at.
pub fn create_tunnel(start: &TunnelStart, sink: &mut impl WalkSink) {
    let TunnelStart {
        seed,
        mut x,
        mut y,
        mut z,
        horizontal,
        vertical,
        start_vertical,
        thickness,
        mut yaw,
        mut pitch,
        from_step: mut step,
        max_steps,
    } = *start;
    let mut random = LegacyRandom::new(seed);
    // The game draws the fork point as a draw over half the walk plus a quarter of it, not the other way
    // round: nextInt(maxSteps / 2) + maxSteps / 4.
    let split = random.next_int_bounded(max_steps / 2) + max_steps / 4;
    let is_steep = random.next_int_bounded(6) == 0;
    let mut pitch_drift = 0.0_f32;
    let mut yaw_drift = 0.0_f32;
    while step < max_steps {
        let size = 1.5
            + f64::from(trig::sin(
                std::f64::consts::PI * f64::from(step) / f64::from(max_steps),
            )) * f64::from(thickness);
        let cos_pitch = trig::cos(f64::from(pitch));
        x += f64::from(trig::cos(f64::from(yaw)) * cos_pitch);
        y += f64::from(trig::sin(f64::from(pitch)));
        z += f64::from(trig::sin(f64::from(yaw)) * cos_pitch);
        pitch *= if is_steep { 0.92 } else { 0.7 };
        pitch += pitch_drift * 0.1;
        yaw += yaw_drift * 0.1;
        let wobble_y = (random.next_float() - random.next_float()) * random.next_float();
        let wobble_x = (random.next_float() - random.next_float()) * random.next_float();
        pitch_drift = pitch_drift * 0.9 + wobble_y * 2.0;
        yaw_drift = yaw_drift * 0.75 + wobble_x * 4.0;
        if step == split && thickness > 1.0 {
            let left_seed = random.next_long();
            let left = random.next_float() * 0.5 + 0.5;
            let left_start = TunnelStart {
                seed: left_seed,
                x,
                y,
                z,
                thickness: left,
                start_vertical: 1.0,
                yaw: yaw - std::f32::consts::FRAC_PI_2,
                pitch: pitch / 3.0,
                from_step: step,
                ..*start
            };
            create_tunnel(&left_start, sink);
            let right_seed = random.next_long();
            let right = random.next_float() * 0.5 + 0.5;
            let right_start = TunnelStart {
                seed: right_seed,
                x,
                y,
                z,
                thickness: right,
                start_vertical: 1.0,
                yaw: yaw + std::f32::consts::FRAC_PI_2,
                pitch: pitch / 3.0,
                from_step: step,
                ..*start
            };
            create_tunnel(&right_start, sink);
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
            radius_y: size * f64::from(start_vertical) * f64::from(vertical),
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

    fn walk(seed: i64, x: f64, y: f64, z: f64, thickness: f32, max_steps: i32) -> Recorder {
        let start = TunnelStart {
            seed,
            x,
            y,
            z,
            horizontal: 1.0,
            vertical: 1.0,
            start_vertical: 1.0,
            thickness,
            yaw: 0.5,
            pitch: 0.0,
            from_step: 0,
            max_steps,
        };
        let mut recorder = Recorder::default();
        create_tunnel(&start, &mut recorder);
        recorder
    }

    /// The same seed and the same start always carve the same ellipsoids.
    #[test]
    fn the_same_seed_walks_the_same_path() {
        let once = walk(42, 8.0, 30.0, 8.0, 1.0, 20);
        let twice = walk(42, 8.0, 30.0, 8.0, 1.0, 20);
        assert_eq!(once.tunnels, twice.tunnels);
        let carved = once.tunnels.len();
        assert!(carved > 0, "a walk of twenty steps carves something");
    }

    /// The size follows the sine of the step: the first ellipsoid is the base radius, the next is larger.
    #[test]
    fn the_ellipsoid_grows_along_the_sine() {
        let recorder = walk(42, 8.0, 30.0, 8.0, 1.0, 20);
        let first = recorder.tunnels[0];
        let second = recorder.tunnels[1];
        assert!((first.radius_xz - 1.5).abs() < 1e-9, "{first:?}");
        let expected = 1.5 + f64::from(trig::sin(std::f64::consts::PI / 20.0));
        assert!(
            (second.radius_xz - expected).abs() < 1e-6,
            "{second:?} against {expected}"
        );
    }

    /// The radii carry the configuration's multipliers, which is what a port that assumed one gets wrong.
    #[test]
    fn the_multipliers_scale_the_ellipsoid() {
        let start = TunnelStart {
            seed: 42,
            x: 8.0,
            y: 30.0,
            z: 8.0,
            horizontal: 1.4,
            vertical: 0.7,
            start_vertical: 1.0,
            thickness: 1.0,
            yaw: 0.5,
            pitch: 0.0,
            from_step: 0,
            max_steps: 20,
        };
        let mut recorder = Recorder::default();
        create_tunnel(&start, &mut recorder);
        let first = recorder.tunnels[0];
        assert!((first.radius_xz - 1.5 * 1.4).abs() < 1e-6, "{first:?}");
        assert!((first.radius_y - 1.5 * 0.7).abs() < 1e-6, "{first:?}");
    }

    /// A thick tunnel forks at the split point instead of fattening into a room.
    #[test]
    fn a_thick_tunnel_forks() {
        let thin = walk(7, 8.0, 30.0, 8.0, 1.0, 24);
        let thick = walk(7, 8.0, 30.0, 8.0, 2.0, 24);
        assert!(
            thick.tunnels.len() > thin.tunnels.len(),
            "a forked walk carves more than a single one: {} against {}",
            thick.tunnels.len(),
            thin.tunnels.len()
        );
    }

    /// The blocks the game's own carver removes for the same walk, counted from
    /// `tools/parity/CarverBlocks.java`. A walk is only the game's if it removes the same set, and a set that
    /// differs by one block is a float that differs by one ulp or a draw that comes one step early.
    #[test]
    fn the_walk_carves_what_the_game_carves() {
        use crate::carver::{CarveOutput, carve_ellipsoid};

        struct Counter {
            blocks: std::collections::BTreeSet<(i32, i32, i32)>,
        }

        impl CarveOutput for Counter {
            fn carve(&mut self, x: i32, y: i32, z: i32) {
                self.blocks.insert((x, y, z));
            }

            fn min_y(&self) -> i32 {
                -64
            }

            fn max_y(&self) -> i32 {
                320
            }
        }

        impl WalkSink for Counter {
            fn reaches(&mut self, _x: f64, _z: f64, _step: i32, _max: i32, _t: f32) -> bool {
                true
            }

            fn carve(&mut self, tunnel: &Tunnel) {
                carve_ellipsoid(
                    0,
                    0,
                    tunnel.x,
                    tunnel.y,
                    tunnel.z,
                    tunnel.radius_xz,
                    tunnel.radius_y,
                    self,
                    |_, _, _, _| false,
                );
            }
        }

        // seed, x, y, z, thickness, steps, blocks the game removes
        let cases: [(i64, f64, f64, f64, f32, i32, usize); 5] = [
            (42, 8.0, 30.0, 8.0, 1.0, 20, 235),
            (7, 8.0, 30.0, 8.0, 2.0, 24, 309),
            (12345, -40.0, 20.0, -40.0, 1.3, 16, 0),
            (999, 100.0, 15.0, -60.0, 0.8, 32, 0),
            (42, 8.0, 30.0, 8.0, 1.0, 40, 204),
        ];
        for (seed, x, y, z, thickness, max_steps, expected) in cases {
            let start = TunnelStart {
                seed,
                x,
                y,
                z,
                horizontal: 1.0,
                vertical: 1.0,
                start_vertical: 1.0,
                thickness,
                yaw: 0.5,
                pitch: 0.0,
                from_step: 0,
                max_steps,
            };
            let mut counter = Counter {
                blocks: std::collections::BTreeSet::new(),
            };
            create_tunnel(&start, &mut counter);
            assert_eq!(
                counter.blocks.len(),
                expected,
                "seed {seed} at {x},{y},{z} with thickness {thickness} over {max_steps} steps"
            );
        }
    }

    #[test]
    fn a_walk_that_cannot_reach_stops() {
        let recorder = walk(42, 8000.0, 30.0, 8000.0, 1.0, 20);
        let carved = recorder.tunnels.len();
        assert_eq!(carved, 0, "a walk that starts out of reach carves nothing");
        assert!(!can_reach(0, 0, 8000.0, 8000.0, 0, 20, 1.0));
        assert!(can_reach(0, 0, 8.0, 8.0, 0, 20, 1.0));
    }
}
