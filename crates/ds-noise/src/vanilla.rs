//! The game's noise field, as behaviour: lattice, offsets, single-precision interpolation.
//!
//! This is the field the terrain generator samples, reconstructed from what the game does rather than copied
//! from its code: a lattice of 256 shuffled indices, three per-field offsets drawn from the same stream, and a
//! gradient noise evaluated in single precision with a smoothstep fade. Every detail here was chosen because
//! the game does it that way, and each one is the difference between a world and a similar-looking world:
//!
//! - the offsets are drawn before the shuffle, so a field is shifted by a value nobody can predict from its
//!   seed alone;
//! - the shuffle's bound shrinks with each step, which is not the same as shuffling with a fixed bound;
//! - the interpolation is `f32`, so doing it in `f64` and rounding at the end is not the same function.

use crate::xoroshiro::Xoroshiro;

/// The sixteen gradients: the twelve cube-edge vectors plus four repeats, in the game's order.
const GRADIENTS: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

/// The period the coordinates wrap at, and half of it.
const WRAP: f64 = 33_554_432.0;
const HALF_WRAP: f64 = 16_777_216.0;

fn wrap(value: f64) -> f64 {
    if (-HALF_WRAP..HALF_WRAP).contains(&value) {
        value
    } else {
        value - ((value / WRAP) + 0.5).floor() * WRAP
    }
}

fn smoothstep(t: f32) -> f32 {
    // The game's `smoothstep` is the quintic, not the cubic the name suggests in other codebases.
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(t: f32, first: f32, second: f32) -> f32 {
    first + t * (second - first)
}

fn grad_dot(hash: usize, x: f32, y: f32, z: f32) -> f32 {
    let gradient = GRADIENTS[hash & 15];
    gradient[0] * x + gradient[1] * y + gradient[2] * z
}

/// One noise field: a lattice, three offsets, and the gradient noise on it.
#[derive(Debug, Clone)]
pub struct VanillaField {
    perms: [u8; 256],
    offset_x: f64,
    offset_y: f64,
    offset_z: f64,
    /// When set, y is snapped to a grid this coarse before the interpolation, which is the game's smear.
    fudge_y_scale: Option<f64>,
}

impl VanillaField {
    /// Build a field by drawing from a stream, in the game's order.
    #[must_use]
    pub fn new(random: &mut Xoroshiro) -> Self {
        let offset_x = random.next_double() * 256.0;
        let offset_y = random.next_double() * 256.0;
        let offset_z = random.next_double() * 256.0;
        let mut perms = [0_u8; 256];
        for (index, slot) in perms.iter_mut().enumerate() {
            *slot = index as u8;
        }
        for index in 0..256 {
            let pick = random.next_int(256 - index as u32) as usize;
            perms.swap(index, index + pick);
        }
        VanillaField {
            perms,
            offset_x,
            offset_y,
            offset_z,
            fudge_y_scale: None,
        }
    }

    /// Build a field whose vertical interpolation is smeared onto a grid `fudge_y_scale` tall.
    ///
    /// The smear is not a smoothing pass: it snaps the position to the grid before interpolating, so the field
    /// takes the same value across a slab of height `fudge_y_scale` and steps between slabs. The blended noise
    /// the old terrain generator uses is built from these.
    #[must_use]
    pub fn new_smeared(random: &mut Xoroshiro, fudge_y_scale: f64) -> Self {
        let mut field = VanillaField::new(random);
        field.fudge_y_scale = Some(fudge_y_scale);
        field
    }

    /// The offsets and the first entries of the lattice, for comparing against the game's own code.
    #[must_use]
    pub fn debug_state(&self) -> (f64, f64, f64, Vec<u8>) {
        (
            self.offset_x,
            self.offset_y,
            self.offset_z,
            self.perms[..12].to_vec(),
        )
    }

    fn permute(&self, index: i32) -> usize {
        usize::from(self.perms[(index & 255) as usize])
    }

    /// The value at a point, in the game's own precision.
    #[must_use]
    pub fn get(&self, x: f64, y: f64, z: f64) -> f32 {
        let raw_y = y;
        let x = wrap(x) + self.offset_x;
        let y = wrap(y) + self.offset_y;
        let z = wrap(z) + self.offset_z;
        let floor_x = x.floor();
        let floor_y = y.floor();
        let floor_z = z.floor();
        let ix = floor_x as i32;
        let iy = floor_y as i32;
        let iz = floor_z as i32;
        let fx = (x - floor_x) as f32;
        let fraction_y = y - floor_y;
        // A smeared field snaps the position onto a grid for the gradients only: the interpolation still uses
        // the true fraction. Using the snapped fraction for both turns the smear into a step function and puts
        // the field somewhere the game's is not.
        let fy = match self.fudge_y_scale {
            None => fraction_y as f32,
            Some(scale) => {
                let within = if raw_y >= 0.0 && raw_y < fraction_y {
                    raw_y
                } else {
                    fraction_y
                };
                let fudge = (within / scale + 1.000_000_011_686_097_4e-7).floor() * scale;
                (fraction_y - fudge) as f32
            }
        };
        let fy_weight = fraction_y as f32;
        let fz = (z - floor_z) as f32;

        let p0 = self.permute(ix);
        let p1 = self.permute(ix + 1);
        let p00 = self.permute((p0 as i32) + iy);
        let p01 = self.permute((p0 as i32) + iy + 1);
        let p10 = self.permute((p1 as i32) + iy);
        let p11 = self.permute((p1 as i32) + iy + 1);

        let corner = |a: usize, b: i32, dx: f32, dy: f32, dz: f32| {
            grad_dot(self.permute((a as i32) + iz + b), dx, dy, dz)
        };

        let v000 = corner(p00, 0_i32, fx, fy, fz);
        let v100 = corner(p10, 0_i32, fx - 1.0, fy, fz);
        let v010 = corner(p01, 0_i32, fx, fy - 1.0, fz);
        let v110 = corner(p11, 0_i32, fx - 1.0, fy - 1.0, fz);
        let v001 = corner(p00, 1_i32, fx, fy, fz - 1.0);
        let v101 = corner(p10, 1_i32, fx - 1.0, fy, fz - 1.0);
        let v011 = corner(p01, 1_i32, fx, fy - 1.0, fz - 1.0);
        let v111 = corner(p11, 1_i32, fx - 1.0, fy - 1.0, fz - 1.0);

        let sx = smoothstep(fx);
        let sy = smoothstep(fy_weight);
        let sz = smoothstep(fz);
        let x00 = lerp(sx, v000, v100);
        let x10 = lerp(sx, v010, v110);
        let x01 = lerp(sx, v001, v101);
        let x11 = lerp(sx, v011, v111);
        let y0 = lerp(sy, x00, x10);
        let y1 = lerp(sy, x01, x11);
        lerp(sz, y0, y1)
    }
}
