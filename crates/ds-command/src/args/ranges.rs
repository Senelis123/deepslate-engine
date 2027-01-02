//! The range arguments.
//!
//! A range is written in the game's own notation: `5` is exactly five, `5..` is five or more, `..5` is five
//! or less and `5..10` is between the two. It is one token, so the reader takes it whole before deciding
//! what it means, and the two dots are read as part of the number rather than as a separator.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// A range of integers. A missing bound is unbounded on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRange {
    /// The lower bound, if one was written.
    pub min: Option<i32>,
    /// The upper bound, if one was written.
    pub max: Option<i32>,
}

/// A range of floats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatRange {
    /// The lower bound, if one was written.
    pub min: Option<f32>,
    /// The upper bound, if one was written.
    pub max: Option<f32>,
}

/// `minecraft:int_range`.
///
/// # Errors
/// The token is neither a number, a half-open range nor a closed one.
pub fn parse_int_range(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let (lower, upper, had_dots) = split_range(reader);
    let min = parse_optional_int(reader, lower)?;
    let max = if had_dots {
        parse_optional_int(reader, upper)?
    } else {
        min
    };
    if min.is_none() && max.is_none() {
        return Err(reader.error(ErrorKind::Argument(
            "Expected value or range of values".to_owned(),
        )));
    }
    Ok(Value::IntRange(IntRange { min, max }))
}

/// `minecraft:float_range`.
///
/// # Errors
/// The token is neither a number, a half-open range nor a closed one.
pub fn parse_float_range(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let (lower, upper, had_dots) = split_range(reader);
    let min = parse_optional_float(reader, lower)?;
    let max = if had_dots {
        parse_optional_float(reader, upper)?
    } else {
        min
    };
    if min.is_none() && max.is_none() {
        return Err(reader.error(ErrorKind::Argument(
            "Expected value or range of values".to_owned(),
        )));
    }
    Ok(Value::FloatRange(FloatRange { min, max }))
}

/// Read the token and split it at the `..`, which is the only place a range differs from a number.
fn split_range<'a>(reader: &mut Reader<'a>) -> (&'a str, &'a str, bool) {
    let start = reader.cursor();
    // A bound stops at a dot, which is what makes `1..10..20` a range and then trailing data rather than a
    // range with a nonsense upper bound.
    while let Some(character) = reader.peek() {
        if matches!(character, ' ' | '.') {
            break;
        }
        reader.skip();
    }
    let lower = &reader.input()[start..reader.cursor()];
    if reader.peek() == Some('.') && reader.peek_at(1) == Some('.') {
        reader.skip();
        reader.skip();
        let upper_start = reader.cursor();
        while let Some(character) = reader.peek() {
            if matches!(character, ' ' | '.') {
                break;
            }
            reader.skip();
        }
        let upper = &reader.input()[upper_start..reader.cursor()];
        return (lower, upper, true);
    }
    (lower, lower, false)
}

fn parse_optional_int(reader: &Reader<'_>, text: &str) -> Result<Option<i32>, SyntaxError> {
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<i32>() {
        Ok(value) => Ok(Some(value)),
        Err(_) => Err(reader.error(ErrorKind::Argument(
            "Expected value or range of values".to_owned(),
        ))),
    }
}

fn parse_optional_float(reader: &Reader<'_>, text: &str) -> Result<Option<f32>, SyntaxError> {
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Ok(Some(value)),
        _ => Err(reader.error(ErrorKind::Argument(
            "Expected value or range of values".to_owned(),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(text: &str) -> Result<IntRange, SyntaxError> {
        let mut reader = Reader::new(text);
        match parse_int_range(&mut reader)? {
            Value::IntRange(range) => Ok(range),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_bare_number_is_an_exact_range() {
        assert_eq!(
            ints("5").unwrap(),
            IntRange {
                min: Some(5),
                max: Some(5)
            }
        );
    }

    #[test]
    fn a_trailing_dots_is_open_above() {
        assert_eq!(
            ints("5..").unwrap(),
            IntRange {
                min: Some(5),
                max: None
            }
        );
    }

    #[test]
    fn a_leading_dots_is_open_below() {
        assert_eq!(
            ints("..5").unwrap(),
            IntRange {
                min: None,
                max: Some(5)
            }
        );
    }

    #[test]
    fn two_numbers_are_a_closed_range() {
        assert_eq!(
            ints("1..10").unwrap(),
            IntRange {
                min: Some(1),
                max: Some(10)
            }
        );
    }

    #[test]
    fn nothing_at_all_is_empty_and_a_bad_number_is_invalid() {
        let mut reader = Reader::new("..");
        assert_eq!(
            parse_int_range(&mut reader).unwrap_err().message(),
            "Expected value or range of values"
        );
        let mut reader = Reader::new("1..x");
        assert_eq!(
            parse_int_range(&mut reader).unwrap_err().message(),
            "Expected value or range of values"
        );
    }
}
