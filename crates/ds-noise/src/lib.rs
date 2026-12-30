//! Octave-stacked Perlin noise.
//!
//! Terrain is noise: a handful of octave-stacked fields at different scales, combined into the shapes a
//! world is made of. This crate is that primitive and nothing else - a seeded lattice, the gradient noise on
//! it, and the octave stack that the game's noise definitions describe with a starting octave and a list of
//! amplitudes.
//!
//! What this is not: the game's noise. The octave stack, the lattice and the gradient function are the
//! standard formulation, and the seed handling here is our own. The game derives each noise instance's seed
//! from the world seed in a way this crate does not reproduce, so a field produced here is statistically the
//! same kind of field and is not the same field. Matching the game's terrain needs that derivation, and it is
//! the next piece of work rather than something this crate quietly pretends to have.
//!
//! The cost is measured rather than assumed: `ds-bench` samples the stack, because the generator will call
//! this tens of millions of times per second of play and the number belongs in the report.

pub mod blended;
pub mod end_islands;
pub mod legacy;
pub mod md5;
pub mod seed;
pub mod simplex;
pub mod vanilla;
pub mod xoroshiro;

/// A permutation of 0..255 used as the lattice hash, doubled so a lookup never wraps.
#[derive(Debug, Clone)]
pub struct Lattice {
    table: [u8; 512],
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

impl Lattice {
    /// Build a lattice from a seed. The same seed always gives the same lattice, on every machine: the
    /// generator is integer arithmetic, not a library random source whose sequence could change.
    #[must_use]
    pub fn from_seed(seed: u64) -> Self {
        let mut values: [u8; 256] = [0; 256];
        for (index, slot) in values.iter_mut().enumerate() {
            *slot = index as u8;
        }
        let mut state = seed;
        // Fisher-Yates, from the top down, with the shuffle driven by the same integer generator.
        for index in (1..256).rev() {
            let pick = (splitmix64(&mut state) % (index as u64 + 1)) as usize;
            values.swap(index, pick);
        }
        let mut table = [0_u8; 512];
        table[..256].copy_from_slice(&values);
        table[256..].copy_from_slice(&values);
        Lattice { table }
    }

    /// The lattice hash at a point, which is the index a gradient is chosen by.
    ///
    /// The three coordinates are folded through the table one after another, which is what makes the field
    /// look uncorrelated along any axis instead of like a grid.
    #[must_use]
    #[allow(clippy::many_single_char_names)]
    pub fn hash(&self, x: i32, y: i32, z: i32) -> usize {
        let xi = (x & 255) as usize;
        let yi = (y & 255) as usize;
        let zi = (z & 255) as usize;
        let first = usize::from(self.table[xi]) + yi;
        let second = usize::from(self.table[first & 255]) + zi;
        usize::from(self.table[second & 255])
    }
}

fn fade(t: f64) -> f64 {
    // 6t^5 - 15t^4 + 10t^3: the quintic that makes the second derivative continuous, which is what keeps
    // terrain from showing the lattice.
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

#[allow(clippy::many_single_char_names)]
fn gradient(hash: usize, x: f64, y: f64, z: f64) -> f64 {
    // The twelve edge gradients of a cube, chosen by the low four bits of the hash.
    let h = hash & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    let first = if h & 1 == 0 { u } else { -u };
    let second = if h & 2 == 0 { v } else { -v };
    first + second
}

/// One Perlin field on a seeded lattice. Values are in roughly -1..1.
#[derive(Debug, Clone)]
pub struct Perlin {
    lattice: Lattice,
}

impl Perlin {
    /// A field for a seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Perlin {
            lattice: Lattice::from_seed(seed),
        }
    }

    /// The value at a point.
    ///
    /// The names are the coordinates themselves, which is how the noise literature writes it and how anyone
    /// reading this expects to find it.
    #[must_use]
    #[allow(clippy::many_single_char_names)]
    pub fn at(&self, x: f64, y: f64, z: f64) -> f64 {
        let floor_x = x.floor();
        let floor_y = y.floor();
        let floor_z = z.floor();
        let xi = floor_x as i32;
        let yi = floor_y as i32;
        let zi = floor_z as i32;
        let fx = x - floor_x;
        let fy = y - floor_y;
        let fz = z - floor_z;
        let u = fade(fx);
        let v = fade(fy);
        let w = fade(fz);

        let corner = |dx: i32, dy: i32, dz: i32| {
            gradient(
                self.lattice.hash(xi + dx, yi + dy, zi + dz),
                fx - f64::from(dx),
                fy - f64::from(dy),
                fz - f64::from(dz),
            )
        };
        let x00 = lerp(u, corner(0, 0, 0), corner(1, 0, 0));
        let x10 = lerp(u, corner(0, 1, 0), corner(1, 1, 0));
        let x01 = lerp(u, corner(0, 0, 1), corner(1, 0, 1));
        let x11 = lerp(u, corner(0, 1, 1), corner(1, 1, 1));
        lerp(w, lerp(v, x00, x10), lerp(v, x01, x11))
    }
}

/// A stack of octaves, as a noise definition describes it: a starting octave and an amplitude per octave.
#[derive(Debug, Clone)]
pub struct NormalNoise {
    octaves: Vec<(Perlin, f64, f64)>,
    normaliser: f64,
}

impl NormalNoise {
    /// Build a stack from a seed, a starting octave and amplitudes.
    ///
    /// Each octave gets its own lattice, seeded from the base seed and the octave index, so two stacks that
    /// share a starting octave do not share a field.
    #[must_use]
    pub fn new(seed: u64, first_octave: i32, amplitudes: &[f64]) -> Self {
        let mut octaves = Vec::with_capacity(amplitudes.len());
        let mut total = 0.0;
        for (index, amplitude) in amplitudes.iter().enumerate() {
            let octave = first_octave + index as i32;
            let scale = 2.0_f64.powi(octave);
            let octave_seed = seed ^ (octave as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            octaves.push((Perlin::new(octave_seed), scale, *amplitude));
            total += amplitude.abs();
        }
        NormalNoise {
            octaves,
            normaliser: if total == 0.0 { 1.0 } else { total },
        }
    }

    /// How many octaves the stack holds.
    #[must_use]
    pub fn octaves(&self) -> usize {
        self.octaves.len()
    }

    /// The value at a point, normalised so the stack stays in roughly -1..1 whatever its amplitudes.
    #[must_use]
    pub fn at(&self, x: f64, y: f64, z: f64) -> f64 {
        let mut sum = 0.0;
        for (perlin, scale, amplitude) in &self.octaves {
            sum += perlin.at(x * scale, y * scale, z * scale) * amplitude;
        }
        sum / self.normaliser
    }
}
