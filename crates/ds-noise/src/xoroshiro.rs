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

    /// A value in `[0, bound)`, by rejection rather than by a plain modulo, so every value is equally likely.
    pub fn next_int(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "a bound of zero has no values in it");
        let bound = u64::from(bound);
        let limit = (u64::from(u32::MAX) + 1) / bound * bound;
        loop {
            let value = u64::from(self.next_long() as u32);
            if value < limit {
                return (value % bound) as u32;
            }
        }
    }
}
