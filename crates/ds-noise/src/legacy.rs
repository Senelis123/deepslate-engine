//! The generator the game calls its legacy random source: a 48-bit linear congruential generator.
//!
//! It is `java.util.Random`'s algorithm, and the game still uses it for everything that predates the
//! xoroshiro switch: the End's island noise is built from it. The details that matter are the seed mixing on
//! construction, the 48-bit modulus, and that `nextInt(bound)` is the rejection form rather than a remainder.

/// The multiplier and increment of the generator.
const MULTIPLIER: u64 = 25_214_903_917;
const INCREMENT: u64 = 11;
/// The modulus, which is two to the forty-eighth.
const MASK: u64 = (1 << 48) - 1;
/// The constant the seed is mixed with on construction.
const SEED_MIX: u64 = 0x5_DEEC_E66D;
/// The factor that turns a 53-bit integer into a double in `[0, 1)`.
const DOUBLE_MULTIPLIER: f64 = 1.0 / 9_007_199_254_740_992.0;

/// A legacy random source.
#[derive(Debug, Clone)]
pub struct LegacyRandom {
    seed: u64,
}

impl LegacyRandom {
    /// A generator from a seed, mixed the way the game mixes it.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        LegacyRandom {
            seed: ((seed as u64) ^ SEED_MIX) & MASK,
        }
    }

    /// The next `bits` bits, as the game's `next(int)`.
    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// The next 32 bits.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// A value in `[0, bound)`, by rejection: a remainder would bias the low values and change the noise.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "a bound of zero has no values in it");
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits - value + (bound - 1) >= 0 {
                return value;
            }
        }
    }

    /// A value in `[0, 1)`.
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26)) << 27;
        let low = i64::from(self.next(27));
        (high + low) as f64 * DOUBLE_MULTIPLIER
    }

    /// Draw and discard `count` values, which is what the game does before building the End's island noise.
    pub fn consume_count(&mut self, count: u32) {
        for _ in 0..count {
            self.next_int();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LegacyRandom;

    #[test]
    fn the_legacy_generator_is_java_util_random() {
        // The game's own `LegacyRandomSource(42)` and `java.util.Random(42)` agree on these, which is the point:
        // the two are the same generator, and if this ever changes the End's islands change with it.
        let mut random = LegacyRandom::new(42);
        assert_eq!(random.next_int(), -1_170_105_035);
        assert_eq!(random.next_int(), 234_785_527);
        assert_eq!(random.next_int(), -1_360_544_799);
    }

    #[test]
    fn a_bounded_draw_is_the_games() {
        // The game's own `LegacyRandomSource(7).nextInt(13)`, five times over.
        let mut random = LegacyRandom::new(7);
        for expected in [3, 12, 3, 10, 8] {
            let value = random.next_int_bounded(13);
            assert!((0..13).contains(&value));
            assert_eq!(value, expected);
        }
    }
}
