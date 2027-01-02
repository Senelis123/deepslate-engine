//! The time argument.
//!
//! A time is a number of ticks with an optional unit letter: `20`, `20t`, `1s` and `1d` are one second, one
//! second, one second and one day. The unit is not decoration - it changes the value by a factor of 20 or
//! 24000 - so it is read with the number rather than after it, and an unknown unit is an error instead of a
//! silent tick count.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// How many ticks a unit is worth.
const TICKS_PER_SECOND: f64 = 20.0;
/// A Minecraft day is 24000 ticks.
const TICKS_PER_DAY: f64 = 24_000.0;

/// `minecraft:time`.
///
/// The number is a double, not a whole number: the game reads it as one and multiplies by the unit, so
/// `1.5s` is thirty ticks. A unit the game does not know is refused by name rather than ignored, because a
/// silent tick count is a command that does something other than what was typed.
///
/// # Errors
/// The token is not a number followed by one of `t`, `s` or `d`, or the tick count is below `min`.
pub fn parse_time(reader: &mut Reader<'_>, min: i64) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let mut number = String::new();
    while let Some(character) = reader.peek() {
        if character.is_ascii_digit() || matches!(character, '.' | '-') {
            number.push(character);
            reader.skip();
        } else {
            break;
        }
    }
    if number.is_empty() {
        let mut error = reader.error(ErrorKind::ExpectedDouble);
        error = error.with_cursor(start);
        return Err(error);
    }
    let Ok(amount) = number.parse::<f64>() else {
        let mut error = reader.error(ErrorKind::InvalidDouble(number));
        error = error.with_cursor(start);
        return Err(error);
    };
    let unit_start = reader.cursor();
    let unit = reader.read_unquoted_string();
    let multiplier = match unit {
        "" | "t" => 1.0,
        "s" => TICKS_PER_SECOND,
        "d" => TICKS_PER_DAY,
        _ => {
            let mut error = reader.error(ErrorKind::Argument("Invalid unit".to_owned()));
            error = error.with_cursor(unit_start);
            return Err(error);
        }
    };
    #[allow(clippy::cast_possible_truncation)]
    let ticks = (amount * multiplier).round() as i64;
    if ticks < min {
        return Err(reader.error(ErrorKind::Argument(format!(
            "The tick count must not be less than {min}: found {ticks}"
        ))));
    }
    Ok(Value::Time(ticks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_number_is_ticks() {
        let mut reader = Reader::new("20");
        assert_eq!(parse_time(&mut reader, 0).unwrap(), Value::Time(20));
    }

    #[test]
    fn the_units_are_ticks_seconds_and_days() {
        for (text, ticks) in [("1t", 1), ("1s", 20), ("1d", 24_000), ("2d", 48_000)] {
            let mut reader = Reader::new(text);
            assert_eq!(
                parse_time(&mut reader, 0).unwrap(),
                Value::Time(ticks),
                "{text}"
            );
        }
    }

    #[test]
    fn a_fractional_second_is_a_whole_number_of_ticks() {
        let mut reader = Reader::new("1.5s");
        assert_eq!(parse_time(&mut reader, 0).unwrap(), Value::Time(30));
    }

    #[test]
    fn an_unknown_unit_is_refused() {
        let mut reader = Reader::new("1m");
        assert_eq!(
            parse_time(&mut reader, 0).unwrap_err().message(),
            "Invalid unit"
        );
    }

    #[test]
    fn a_minimum_is_enforced_after_the_unit_is_applied() {
        let mut reader = Reader::new("0");
        assert_eq!(
            parse_time(&mut reader, 1).unwrap_err().message(),
            "The tick count must not be less than 1: found 0"
        );
        let mut reader = Reader::new("1s");
        assert_eq!(parse_time(&mut reader, 1).unwrap(), Value::Time(20));
    }
}
