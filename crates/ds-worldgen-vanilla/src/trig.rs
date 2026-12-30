//! The game's sine and cosine, which are not the library's.
//!
//! `Mth.sin` and `Mth.cos` look up a table of 65 536 floats instead of computing anything: the angle is scaled by
//! 10430.378350470453 and rounded, and the low sixteen bits of that index into the table. It is faster and it is
//! different - by up to a millionth - from the library's sine, and in a carver that difference accumulates along
//! a walk of a hundred steps and moves the last ellipsoid by a block.
//!
//! The table is the game's own: 65 536 samples of a real sine over a full turn, stored as single precision.

use std::sync::OnceLock;

/// The scale the game multiplies an angle by before indexing its table.
const SCALE: f64 = 10_430.378_350_470_453;
/// How many samples the table holds, which is a power of two the index is masked to.
const LENGTH: usize = 65_536;
/// A quarter turn in table entries, which is how the game turns a sine into a cosine.
const QUARTER: f64 = 16_384.0;

fn table() -> &'static [f32; LENGTH] {
    static TABLE: OnceLock<Box<[f32; LENGTH]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut values = Box::new([0.0_f32; LENGTH]);
        for (index, value) in values.iter_mut().enumerate() {
            *value = ((index as f64) * std::f64::consts::PI * 2.0 / LENGTH as f64).sin() as f32;
        }
        values
    })
}

fn entry(index: f64) -> f32 {
    let rounded = (index + 0.5) as i64;
    table()[(rounded & (LENGTH as i64 - 1)) as usize]
}

/// The game's sine of an angle in radians.
#[must_use]
pub fn sin(angle: f64) -> f32 {
    if angle >= 0.0 {
        entry(angle * SCALE)
    } else {
        -entry(-angle * SCALE)
    }
}

/// The game's cosine of an angle in radians.
#[must_use]
pub fn cos(angle: f64) -> f32 {
    let scaled = if angle >= 0.0 {
        angle * SCALE
    } else {
        -angle * SCALE
    };
    entry(scaled + QUARTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_is_one() {
        assert_eq!(sin(std::f64::consts::FRAC_PI_2), 1.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(sin(0.0), 0.0);
    }

    #[test]
    fn the_table_is_the_games() {
        // The game's own values for four angles, taken from its table rather than computed here.
        assert_eq!(sin(1.0), 0.841_451_4);
        assert_eq!(cos(1.0), 0.540_332_85);
        assert_eq!(sin(-2.5), -0.598_468);
        assert_eq!(cos(-2.5), -0.801_146_75);
    }
}
