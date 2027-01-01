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
    /// The second value of the last gaussian pair, held exactly as the game holds it, because the next call
    /// returns it instead of drawing and that skip is part of the sequence.
    next_next_gaussian: Option<f64>,
}

impl LegacyRandom {
    /// A generator from a seed, mixed the way the game mixes it.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        LegacyRandom {
            seed: ((seed as u64) ^ SEED_MIX) & MASK,
            next_next_gaussian: None,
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

    /// The next gaussian draw, by the polar method the game's `MarsagliaPolarGaussian` uses.
    ///
    /// Two doubles per attempt, thrown away until they land inside the unit circle and not on its centre, then
    /// one square root and one log. The second value of the pair is kept for the following call, so a caller
    /// that draws twice spends two doubles rather than four.
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(value) = self.next_next_gaussian.take() {
            return value;
        }
        let (first, second, squared) = loop {
            let first = 2.0 * self.next_double() - 1.0;
            let second = 2.0 * self.next_double() - 1.0;
            let squared = first * first + second * second;
            if squared < 1.0 && squared != 0.0 {
                break (first, second, squared);
            }
        };
        let factor = (-2.0 * squared.ln() / squared).sqrt();
        self.next_next_gaussian = Some(second * factor);
        first * factor
    }

    /// A coin: one bit, as the game's `nextBoolean` takes it.
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// A value in `[0, 1)`.
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26)) << 27;
        let low = i64::from(self.next(27));
        (high + low) as f64 * DOUBLE_MULTIPLIER
    }

    /// Set the generator's state from a seed, mixed the way construction mixes it.
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ SEED_MIX) & MASK;
        // The game's gaussian source is reset with the seed, so a held second value does not survive it.
        self.next_next_gaussian = None;
    }

    /// The next 64 bits, as the game's `nextLong`: two 32-bit draws, high first.
    pub fn next_long(&mut self) -> i64 {
        let high = i64::from(self.next(32));
        let low = i64::from(self.next(32));
        (high << 32).wrapping_add(low)
    }

    /// A value in `[0, 1)` from 24 bits, as the game's `nextFloat`.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * (1.0 / 16_777_216.0)
    }

    /// The seed a large feature uses in a chunk, which is what decides whether a carver starts there.
    ///
    /// The seed is set, two longs are drawn, and the chunk's coordinates are mixed with them and with the seed
    /// again. Every carver of a chunk is asked with this seed plus its own index, so the carvers do not all start
    /// in the same chunks.
    pub fn set_large_feature_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) {
        self.set_seed(seed);
        let first = self.next_long();
        let second = self.next_long();
        let mixed =
            i64::from(chunk_x).wrapping_mul(first) ^ i64::from(chunk_z).wrapping_mul(second) ^ seed;
        self.set_seed(mixed);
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
    fn the_large_feature_float_is_the_games() {
        // The game's own values, seed 430752881, for four chunks and the first three carver indices.
        let seed = 430_752_881_i64;
        let cases: [(i32, i32, i64, f32); 4] = [
            (0, 0, 0, 0.166_888_12),
            (-1, -1, 0, 0.807_065_67),
            (5, -7, 2, 0.058_705_032),
            (-21, -21, 1, 0.774_628_2),
        ];
        for (chunk_x, chunk_z, index, expected) in cases {
            let mut random = LegacyRandom::new(0);
            random.set_large_feature_seed(seed.wrapping_add(index), chunk_x, chunk_z);
            assert_eq!(random.next_float(), expected, "{chunk_x} {chunk_z} {index}");
        }
    }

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

    /// The gaussian draw against the game itself: eight values from `LegacyRandomSource(12345L)`,
    /// taken from the running 26.4.1 server jar and compared as raw bits, so no rounding hides a
    /// disagreement.
    #[test]
    fn gaussian_matches_the_game() {
        let expected = [
            0xbfc8_0a1f_fe3d_6b0b_u64,
            0x3fe2_d478_5fc8_0083,
            0x3fee_5c9b_d7c8_e902,
            0xbfdf_a24b_9a88_7588,
            0xbff3_9318_653b_97f7,
            0xbfe6_55b2_4303_2927,
            0xbfe8_df06_be75_13e9,
            0x4000_8b48_2522_7c3f,
        ];
        let mut random = LegacyRandom::new(12_345);
        for (draw, bits) in expected.into_iter().enumerate() {
            assert_eq!(
                random.next_gaussian().to_bits(),
                bits,
                "draw {draw} of the gaussian sequence"
            );
        }
    }

    /// Setting the seed drops the held second gaussian, as the game's gaussian source is reset with its source:
    /// a stream restarted at the same seed draws the same first value rather than the leftover of the pair.
    #[test]
    fn setting_the_seed_drops_the_held_gaussian() {
        let mut random = LegacyRandom::new(12_345);
        let first = random.next_gaussian().to_bits();
        let _ = random.next_gaussian();
        random.set_seed(12_345);
        assert_eq!(random.next_gaussian().to_bits(), first);
    }
}
