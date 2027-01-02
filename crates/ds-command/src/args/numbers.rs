//! The numeric arguments.
//!
//! Each one reads the same run of characters and then checks the range the report gave it, so the only
//! difference between `integer 0..100` and `integer` is which error a player sees. The order matters: the
//! token is judged as a number first ("Invalid integer"), and only a number that parsed is judged against
//! the bounds ("Integer must not be less than 0: found -1").

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// `minecraft:integer`, bounded as the report says.
///
/// # Errors
/// The token is not an integer, or is outside `min..=max`.
pub fn parse_integer(reader: &mut Reader<'_>, min: i32, max: i32) -> Result<Value, SyntaxError> {
    let value = reader.read_int()?;
    if value < min {
        return Err(reader.error(ErrorKind::IntegerTooLow { min, found: value }));
    }
    if value > max {
        return Err(reader.error(ErrorKind::IntegerTooHigh { max, found: value }));
    }
    Ok(Value::Int(value))
}

/// `minecraft:long`.
///
/// # Errors
/// The token is not a long, or is outside `min..=max`.
pub fn parse_long(reader: &mut Reader<'_>, min: i64, max: i64) -> Result<Value, SyntaxError> {
    let value = reader.read_long()?;
    if value < min {
        return Err(reader.error(ErrorKind::LongTooLow { min, found: value }));
    }
    if value > max {
        return Err(reader.error(ErrorKind::LongTooHigh { max, found: value }));
    }
    Ok(Value::Long(value))
}

/// `minecraft:double`.
///
/// # Errors
/// The token is not a double, or is outside `min..=max`.
pub fn parse_double(reader: &mut Reader<'_>, min: f64, max: f64) -> Result<Value, SyntaxError> {
    let value = reader.read_double()?;
    if value < min {
        return Err(reader.error(ErrorKind::DoubleTooLow { min, found: value }));
    }
    if value > max {
        return Err(reader.error(ErrorKind::DoubleTooHigh { max, found: value }));
    }
    Ok(Value::Double(value))
}

/// `minecraft:float`.
///
/// # Errors
/// The token is not a float, or is outside `min..=max`.
pub fn parse_float(reader: &mut Reader<'_>, min: f32, max: f32) -> Result<Value, SyntaxError> {
    let value = reader.read_float()?;
    if value < min {
        return Err(reader.error(ErrorKind::FloatTooLow { min, found: value }));
    }
    if value > max {
        return Err(reader.error(ErrorKind::FloatTooHigh { max, found: value }));
    }
    Ok(Value::Float(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_out_of_range_reports_the_bound_and_the_value() {
        let mut reader = Reader::new("-1");
        let error = parse_integer(&mut reader, 0, 100).unwrap_err();
        assert_eq!(
            *error.kind(),
            ErrorKind::IntegerTooLow { min: 0, found: -1 }
        );
        assert_eq!(error.message(), "Integer must not be less than 0: found -1");
    }

    #[test]
    fn a_token_that_is_not_a_number_is_a_different_error_than_one_out_of_range() {
        let mut reader = Reader::new("abc");
        assert_eq!(
            *parse_integer(&mut reader, 0, 100).unwrap_err().kind(),
            ErrorKind::ExpectedInt
        );
        let mut reader = Reader::new("1.5");
        assert_eq!(
            *parse_integer(&mut reader, 0, 100).unwrap_err().kind(),
            ErrorKind::InvalidInt("1.5".to_owned())
        );
    }

    #[test]
    fn the_widest_defaults_accept_what_the_game_accepts() {
        let mut reader = Reader::new("2147483647");
        assert_eq!(
            parse_integer(&mut reader, i32::MIN, i32::MAX).unwrap(),
            Value::Int(i32::MAX)
        );
        let mut reader = Reader::new("-1.5");
        assert_eq!(
            parse_double(&mut reader, f64::MIN, f64::MAX).unwrap(),
            Value::Double(-1.5)
        );
    }
}
