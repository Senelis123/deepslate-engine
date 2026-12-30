//! The two-dimensional simplex noise the End's islands are shaped by.
//!
//! Simplex noise is a different lattice from the Perlin field the overworld is built on: the cells are
//! triangles, the contributions fall off as the fourth power of the distance, and the result is scaled by 70.
//! The End's island height is the only thing in the world generation that uses it, and it is built from the
//! legacy generator rather than the world's xoroshiro stream.

use crate::legacy::LegacyRandom;

/// The gradients the corner hash indexes, in the game's order: the twelve edge vectors of a cube.
const GRADIENTS: [[f64; 3]; 12] = [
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
];

/// The lattice skew and the unskew factor, from the square-to-triangle transform. Written as the formulas
/// rather than as decimals, because a decimal copied by hand is a constant nobody can check.
const SQRT_3: f64 = 1.732_050_807_568_877_2;
const F2: f64 = 0.5 * (SQRT_3 - 1.0);
const G2: f64 = (3.0 - SQRT_3) / 6.0;

/// A simplex noise field.
#[derive(Debug, Clone)]
pub struct SimplexNoise {
    perms: [u8; 256],
}

impl SimplexNoise {
    /// Build a field by drawing from a legacy stream, in the game's order: three offsets, then the shuffle.
    ///
    /// The offsets are drawn and multiplied by the field's scale, which the End's noise sets to zero: the
    /// draws still happen, so the shuffle starts three values later than it otherwise would.
    #[must_use]
    pub fn new(random: &mut LegacyRandom) -> Self {
        for _ in 0..3 {
            let _ = random.next_double();
        }
        let mut perms = [0_u8; 256];
        for (index, slot) in perms.iter_mut().enumerate() {
            *slot = index as u8;
        }
        for index in 0..256 {
            let pick = index + random.next_int_bounded(256 - index as i32) as usize;
            perms.swap(index, pick);
        }
        SimplexNoise { perms }
    }

    fn permute(&self, index: i32) -> i32 {
        i32::from(self.perms[(index & 255) as usize])
    }

    fn corner(hash: i32, x: f64, y: f64) -> f64 {
        let falloff = 0.5 - x * x - y * y;
        if falloff < 0.0 {
            return 0.0;
        }
        let squared = falloff * falloff;
        let gradient = GRADIENTS[hash as usize % 12];
        squared * squared * (gradient[0] * x + gradient[1] * y)
    }

    /// The value at a point.
    #[must_use]
    pub fn get(&self, x: f64, y: f64) -> f32 {
        let skew = (x + y) * F2;
        let cell_x = (x + skew).floor() as i32;
        let cell_y = (y + skew).floor() as i32;
        let unskew = f64::from(cell_x + cell_y) * G2;
        let x0 = x - (f64::from(cell_x) - unskew);
        let y0 = y - (f64::from(cell_y) - unskew);
        let (step_x, step_y) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - f64::from(step_x) + G2;
        let y1 = y0 - f64::from(step_y) + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;
        let index_x = cell_x & 255;
        let index_y = cell_y & 255;
        let first = self.permute(index_x + self.permute(index_y)) % 12;
        let second = self.permute(index_x + step_x + self.permute(index_y + step_y)) % 12;
        let third = self.permute(index_x + 1 + self.permute(index_y + 1)) % 12;
        let total = SimplexNoise::corner(first, x0, y0)
            + SimplexNoise::corner(second, x1, y1)
            + SimplexNoise::corner(third, x2, y2);
        (70.0 * total) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::SimplexNoise;
    use crate::legacy::LegacyRandom;

    #[test]
    fn the_same_seed_is_the_same_field() {
        let build = || {
            let mut random = LegacyRandom::new(1);
            SimplexNoise::new(&mut random)
        };
        let first = build();
        let second = build();
        for step in 0..100 {
            let x = f64::from(step) * 0.37;
            assert_eq!(first.get(x, x * 0.5), second.get(x, x * 0.5));
        }
    }

    #[test]
    fn the_field_is_bounded_and_varies() {
        let mut random = LegacyRandom::new(1);
        let noise = SimplexNoise::new(&mut random);
        let mut lowest = f32::INFINITY;
        let mut highest = f32::NEG_INFINITY;
        for step in 0..2_000 {
            let x = f64::from(step) * 0.13;
            let value = noise.get(x, x * 0.31);
            lowest = lowest.min(value);
            highest = highest.max(value);
        }
        assert!(
            lowest > -2.0 && highest < 2.0,
            "values ran {lowest}..{highest}"
        );
        assert!(
            highest - lowest > 0.2,
            "the field should vary: {lowest}..{highest}"
        );
    }
}
