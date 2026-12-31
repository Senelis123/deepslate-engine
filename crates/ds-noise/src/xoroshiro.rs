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
        let mixed = mix_stafford13(seed);
        let low = mixed ^ 7_640_891_576_956_012_809;
        let high = low.wrapping_add(-7_046_029_254_386_353_131);
        Self::new(low as u64, high as u64)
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
