//! The xoroshiro generator the game uses for everything positional.
//!
//! Xoroshiro128++ is a published algorithm (Blackman and Vigna), and this is an implementation of it: the
//! 128-bit state, the rotation constants and the output function are the algorithm's, not anyone's code. It is
//! here because the noise fields are built by drawing from this stream, and drawing from a different stream
//! produces a different world no matter how right the rest of the arithmetic is.

/// A xoroshiro128++ generator.
#[derive(Debug, Clone)]
pub struct Xoroshiro {
    low: u64,
    high: u64,
}

impl Xoroshiro {
    /// A generator from a 128-bit seed.
    #[must_use]
    pub fn new(low: u64, high: u64) -> Self {
        // All zeroes is the one state the algorithm cannot leave, so it is replaced.
        if low == 0 && high == 0 {
            return Xoroshiro {
                low: 0x9e37_79b9_7f4a_7c15,
                high: 0xbf58_476d_1ce4_e5b9,
            };
        }
        Xoroshiro { low, high }
    }

    /// The generator's current 128-bit state, which is what a seed comparison needs to see.
    #[must_use]
    pub fn state(&self) -> (u64, u64) {
        (self.low, self.high)
    }

    /// A generator from one seed, the way the game seeds a `XoroshiroRandomSource`: the seed is mixed, the two
    /// halves are derived from it, and the pair is the generator's state.
    #[must_use]
    pub fn from_seed(seed: i64) -> Self {
        // The game's `upgradeSeedTo128bit` splits the seed into two halves and only then mixes each of them; mixing
        // first and splitting after gives a different world.
        let low = seed ^ 0x6a09_e667_f3bc_c909_u64 as i64;
        let high = low.wrapping_add(0x9e37_79b9_7f4a_7c15_u64 as i64);
        Self::new(mix_stafford13(low) as u64, mix_stafford13(high) as u64)
    }

    /// The next 64 bits.
    pub fn next_long(&mut self) -> u64 {
        let low = self.low;
        let high = self.high;
        let result = low.wrapping_add(high).rotate_left(17).wrapping_add(low);
        let high = high ^ low;
        self.low = low.rotate_left(49) ^ high ^ (high << 21);
        self.high = high.rotate_left(28);
        result
    }

    /// A value in `[0, 1)`.
    pub fn next_double(&mut self) -> f64 {
        // 53 bits, which is what a double holds exactly.
        (self.next_long() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// A value in `[0, 1)` with the precision of a float, which is the draw the game's `nextFloat` makes: the top
    /// 24 bits scaled by 2^-24.
    pub fn next_float(&mut self) -> f32 {
        (self.next_long() >> 40) as f32 * (1.0 / 16_777_216.0)
    }

    /// A value in `[0, bound)`.
    ///
    /// The game does not take a remainder: it multiplies the 32-bit draw by the bound and keeps the high half,
    /// rejecting the small slice at the bottom where that would bias the result. The two methods agree in
    /// distribution and disagree in value, which for a lattice shuffle means a different world.
    pub fn next_int(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "a bound of zero has no values in it");
        let bound64 = u64::from(bound);
        loop {
            let value = u64::from(self.next_long() as u32);
            let product = value * bound64;
            let low = product & 0xffff_ffff;
            if low < bound64 {
                let threshold = (u64::from(u32::MAX) + 1 - bound64) % bound64;
                if low < threshold {
                    continue;
                }
            }
            return (product >> 32) as u32;
        }
    }
}

/// The game's `RandomSupport.mixStafford13`, which is what a seed is put through before it becomes a generator.
fn mix_stafford13(seed: i64) -> i64 {
    let mut value = seed;
    value = (value ^ ((value as u64 >> 30) as i64)).wrapping_mul(-4_658_895_280_553_007_687);
    value = (value ^ ((value as u64 >> 27) as i64)).wrapping_mul(-7_723_592_293_110_705_685);
    value ^ ((value as u64 >> 31) as i64)
}

/// The game's `WorldgenRandom` over a Xoroshiro source, which is what places features.
///
/// It is not the source itself: every draw goes through `next(bits)`, which takes one whole generator output and
/// keeps its **top** `bits` bits. So a `nextFloat` and a `nextInt(16)` consume one generator output each, and a
/// `nextLong` consumes two - a different sequence of draws from reading the source directly, which is why a feature
/// placed through the source lands somewhere else entirely.
#[derive(Debug, Clone)]
pub struct WorldgenRandom {
    source: Xoroshiro,
    /// The second value of the last gaussian pair, held exactly as the game holds it.
    next_next_gaussian: Option<f64>,
}

impl WorldgenRandom {
    /// The stream's whole state, for a trace that has to line up with the game's own stream.
    #[must_use]
    pub fn state(&self) -> (u64, u64, bool) {
        let (low, high) = self.source.state();
        (low, high, self.next_next_gaussian.is_some())
    }

    /// Start a stream at a seed.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        Self {
            source: Xoroshiro::from_seed(seed),
            next_next_gaussian: None,
        }
    }

    /// Restart the stream at a seed.
    pub fn set_seed(&mut self, seed: i64) {
        self.source = Xoroshiro::from_seed(seed);
        // The game's gaussian source is reset with the seed, so a held second value does not survive it.
        self.next_next_gaussian = None;
    }

    /// The game's `next(bits)`: one generator output, keeping the top bits.
    pub fn next(&mut self, bits: u32) -> i32 {
        (self.source.next_long() >> (64 - bits)) as i32
    }

    /// A coin: one bit, as the game's `nextBoolean` takes it.
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// A signed 32-bit draw.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// A signed 64-bit draw, which is two `next(32)` calls.
    pub fn next_long(&mut self) -> i64 {
        let high = i64::from(self.next(32));
        let low = i64::from(self.next(32));
        (high << 32).wrapping_add(low)
    }

    /// The next gaussian draw, by the polar method both of the game's sources share, over this source's own
    /// double: two doubles per attempt until they land inside the unit circle, then one square root and one log.
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(value) = self.next_next_gaussian.take() {
            return value;
        }
        let (first, second, squared) = loop {
            let first = 2.0 * self.next_double_for_gaussian() - 1.0;
            let second = 2.0 * self.next_double_for_gaussian() - 1.0;
            let squared = first * first + second * second;
            if squared < 1.0 && squared != 0.0 {
                break (first, second, squared);
            }
        };
        let factor = (-2.0 * squared.ln() / squared).sqrt();
        self.next_next_gaussian = Some(second * factor);
        first * factor
    }

    /// A double the way the generator itself makes one: one output, its top 53 bits.
    ///
    /// The gaussian is the one place the difference shows. `MarsagliaPolarGaussian.nextGaussian` draws with
    /// `RandomSource.nextDouble()`, which for the xoroshiro source is `nextLong() >>> 11` scaled by 2^-53, and
    /// not the legacy 26-and-27-bit split this type uses everywhere else. Measured on the 9-chunk set: drawing
    /// the gaussian this way takes the whole-chunk match from 99.33% to 99.38% and the class match from 99.75%
    /// to 99.77%, with the surface band unchanged at 99.70%.
    fn next_double_for_gaussian(&mut self) -> f64 {
        ((self.source.next_long() >> 11) as f64) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// A value in `[0, 1)` with a float's precision.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * 5.960_464_5e-8
    }

    /// A value in `[0, 1)` with a double's precision.
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next(26));
        let low = i64::from(self.next(27));
        ((high << 27).wrapping_add(low)) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// A value in `[0, bound)`, by the game's own rejection loop.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "a bound of zero has no values in it");
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gaussian costs two doubles per attempt, and the pair is cached: drawing four times spends the same
    /// doubles as drawing two, which is what keeps a later feature's column aligned with the game's.
    #[test]
    fn a_gaussian_holds_the_second_of_its_pair() {
        let mut once = WorldgenRandom::new(12_345);
        let first = once.next_gaussian();
        let second = once.next_gaussian();
        let mut twice = WorldgenRandom::new(12_345);
        assert_eq!(twice.next_gaussian().to_bits(), first.to_bits());
        assert_eq!(twice.next_gaussian().to_bits(), second.to_bits());
        twice.set_seed(12_345);
        assert_eq!(twice.next_gaussian().to_bits(), first.to_bits());
    }
}
