//! The cave carver: a random walk that removes blocks.
//!
//! A cave is not a shape, it is a path. Each carving picks a start inside a chunk, a direction, a thickness and a
//! length, then walks the path one block at a time, dragging an ellipsoid along with it. The ellipsoid's radius
//! grows towards the middle of the walk and shrinks at the ends, which is what makes a cave narrow at its mouth
//! and wide in the middle, and every few steps the path wiggles, which is what stops it being a straight line.
//!
//! Occasionally a carving opens a room instead, and occasionally a thick path splits in two.

use ds_noise::legacy::LegacyRandom;

use crate::carver::{carve_ellipsoid, skip_below_floor, thickness_with_bias, CarveOutput};
use crate::provider::{AnchorContext, FloatProvider, HeightProvider, IntProvider};
use crate::trig::{cos, sin};

/// How far from its own chunk a carving reaches, in sections.
pub const RANGE: i32 = 4;

/// A cave carver's configuration, which is what a carver file holds.
#[derive(Debug, Clone, PartialEq)]
pub struct CaveCarver {
    /// How often a carving starts here.
    pub probability: f32,
    /// Where a carving starts vertically.
    pub y: HeightProvider,
    /// How many paths a carving starts.
    pub count: IntProvider,
    /// How thick a path is.
    pub thickness: FloatProvider,
    /// Whether a few paths are much thicker than the rest.
    pub weird_thickness_bias: bool,
    /// How flattened a room is.
    pub room_vertical_radius_multiplier: FloatProvider,
    /// How wide a path is.
    pub horizontal_radius_multiplier: FloatProvider,
    /// How tall a path is.
    pub vertical_radius_multiplier: FloatProvider,
    /// How tall a path is where it starts.
    pub start_vertical_radius_multiplier: FloatProvider,
    /// The height below which a path leaves blocks alone, in the path's own normalized space.
    pub floor_level: FloatProvider,
}

/// Whether a walk still has room to reach a chunk.
///
/// The walk has a fixed number of steps left, so the furthest it can travel is that many blocks, and a chunk
/// further away than that plus the path's own width cannot be touched.
#[must_use]
pub fn can_reach(
    chunk_x: i32,
    chunk_z: i32,
    x: f64,
    z: f64,
    step: i32,
    max_steps: i32,
    radius: f32,
) -> bool {
    let middle_x = f64::from(chunk_x * 16 + 8);
    let middle_z = f64::from(chunk_z * 16 + 8);
    let offset_x = x - middle_x;
    let offset_z = z - middle_z;
    let remaining = f64::from(max_steps - step);
    let reach = f64::from(radius + 2.0 + 16.0);
    offset_x * offset_x + offset_z * offset_z - remaining * remaining <= reach * reach
}

impl CaveCarver {
    /// Carve every path this carver starts in a chunk.
    #[allow(clippy::too_many_arguments)]
    pub fn carve(
        &self,
        anchors: &AnchorContext,
        random: &mut LegacyRandom,
        target_x: i32,
        target_z: i32,
        out: &mut impl CarveOutput,
    ) {
        let max_steps_base = ((RANGE * 2 - 1) << 4) as i32;
        let count = self.count.sample(random);
        for _ in 0..count {
            let x = f64::from(target_x * 16 + random.next_int_bounded(16));
            let y = f64::from(self.y.sample(random, anchors));
            let z = f64::from(target_z * 16 + random.next_int_bounded(16));
            let horizontal = f64::from(self.horizontal_radius_multiplier.sample(random));
            let vertical = f64::from(self.vertical_radius_multiplier.sample(random));
            let start_vertical = f64::from(self.start_vertical_radius_multiplier.sample(random));
            let floor = f64::from(self.floor_level.sample(random));
            let skip = |offset_x: f64, offset_y: f64, offset_z: f64, _height: i32| {
                skip_below_floor(offset_x, offset_y, offset_z, floor)
            };
            let mut paths = 1;
            if random.next_int_bounded(4) == 0 {
                let room_vertical = f64::from(self.room_vertical_radius_multiplier.sample(random));
                let radius = 1.0 + random.next_float() * 6.0;
                self.create_room(target_x, target_z, x, y, z, radius, room_vertical, out, &skip);
            }
            paths += random.next_int_bounded(4);
            for _ in 0..paths {
                let yaw = random.next_float() * 6.283_185_5;
                let pitch = (random.next_float() - 0.5) / 4.0;
                let thickness = thickness_with_bias(&self.thickness, self.weird_thickness_bias, random);
                let max_steps = max_steps_base - random.next_int_bounded(max_steps_base / 4);
                let seed = random.next_long();
                self.create_tunnel(
                    target_x,
                    target_z,
                    seed,
                    x,
                    y,
                    z,
                    horizontal,
                    vertical,
                    start_vertical,
                    thickness,
                    yaw,
                    pitch,
                    0,
                    max_steps,
                    out,
                    &skip,
                );
            }
        }
    }

    /// Open a room, which is one flattened ellipsoid.
    #[allow(clippy::too_many_arguments)]
    fn create_room(
        &self,
        target_x: i32,
        target_z: i32,
        x: f64,
        y: f64,
        z: f64,
        radius: f32,
        room_vertical: f64,
        out: &mut impl CarveOutput,
        skip: &impl Fn(f64, f64, f64, i32) -> bool,
    ) {
        let vertical = 1.5 + f64::from(sin(std::f64::consts::FRAC_PI_2) * radius);
        let horizontal = vertical * room_vertical;
        carve_ellipsoid(
            target_x, target_z, x + 1.0, y, z, vertical, horizontal, out, skip,
        );
    }

    /// Walk one path, dragging an ellipsoid along it.
    #[allow(clippy::too_many_arguments)]
    fn create_tunnel(
        &self,
        target_x: i32,
        target_z: i32,
        seed: i64,
        mut x: f64,
        mut y: f64,
        mut z: f64,
        horizontal: f64,
        vertical: f64,
        start_vertical: f64,
        thickness: f32,
        mut yaw: f32,
        mut pitch: f32,
        step: i32,
        max_steps: i32,
        out: &mut impl CarveOutput,
        skip: &impl Fn(f64, f64, f64, i32) -> bool,
    ) {
        let mut random = LegacyRandom::new(seed);
        let split_at = step + max_steps / 2 + max_steps / 4;
        let steep = random.next_int_bounded(6) == 0;
        let mut wiggle_x = 0.0_f32;
        let mut wiggle_y = 0.0_f32;
        for index in step..max_steps {
            let angle = index as f32 * std::f32::consts::PI / max_steps as f32;
            let size = 1.5 + f64::from(sin(f64::from(angle)) * thickness);
            let radius_y = size * start_vertical;
            let cos_pitch = cos(f64::from(pitch));
            x += f64::from(cos(f64::from(yaw)) * cos_pitch);
            y += f64::from(sin(f64::from(pitch)));
            z += f64::from(sin(f64::from(yaw)) * cos_pitch);
            pitch *= if steep { 0.92 } else { 0.7 };
            pitch += wiggle_y * 0.1;
            yaw += wiggle_x * 0.1;
            wiggle_y *= 0.9;
            wiggle_x *= 0.75;
            wiggle_y += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
            wiggle_x += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
            if index == split_at && thickness > 1.0 {
                for side in [-1.0_f32, 1.0] {
                    let seed = random.next_long();
                    self.create_tunnel(
                        target_x,
                        target_z,
                        seed,
                        x,
                        y,
                        z,
                        horizontal,
                        vertical,
                        1.0,
                        random.next_float() * 0.5 + 0.5,
                        yaw + side * std::f32::consts::FRAC_PI_2,
                        pitch / 3.0,
                        index,
                        max_steps,
                        out,
                        skip,
                    );
                }
                return;
            }
            if random.next_int_bounded(4) == 0 {
                continue;
            }
            if !can_reach(target_x, target_z, x, z, index, max_steps, thickness) {
                return;
            }
            carve_ellipsoid(
                target_x,
                target_z,
                x,
                y,
                z,
                size * horizontal,
                radius_y * vertical,
                out,
                skip,
            );
        }
    }
}
