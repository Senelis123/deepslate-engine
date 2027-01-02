//! The coordinate arguments.
//!
//! Every coordinate in a command is three things at once: a number, a flag saying whether it is relative
//! (`~5` means five from where the source is) and a flag saying whether it is local (`^5` means five along
//! the source's own axes). The parser's job is to keep all three, because `~0` and `0` are different
//! arguments that often produce the same position, and a command that loses the distinction cannot be
//! resolved correctly for a source that has moved.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// One coordinate of a position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinate {
    /// The number as typed, or zero when only the prefix was written.
    pub value: f64,
    /// `~`: measured from the source's position.
    pub relative: bool,
    /// `^`: measured along the source's own axes.
    pub local: bool,
}

impl Coordinate {
    /// An absolute coordinate.
    #[must_use]
    pub fn absolute(value: f64) -> Self {
        Self {
            value,
            relative: false,
            local: false,
        }
    }
}

/// A position with fractional coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    /// East-west.
    pub x: Coordinate,
    /// Height.
    pub y: Coordinate,
    /// North-south.
    pub z: Coordinate,
    /// Whether the game centres the block the position falls in.
    pub auto_center: bool,
}

/// A horizontal position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    /// East-west.
    pub x: Coordinate,
    /// North-south.
    pub z: Coordinate,
    /// Whether the game centres the block the position falls in.
    pub auto_center: bool,
}

/// A block position: three coordinates the game will floor to whole blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockPos {
    /// East-west.
    pub x: Coordinate,
    /// Height.
    pub y: Coordinate,
    /// North-south.
    pub z: Coordinate,
}

/// A column position: two coordinates, with no height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnPos {
    /// East-west.
    pub x: Coordinate,
    /// North-south.
    pub z: Coordinate,
}

/// A rotation: yaw and pitch, in degrees, each of which may be relative to the source's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotation {
    /// Yaw in degrees.
    pub yaw: f32,
    /// Pitch in degrees.
    pub pitch: f32,
    /// Whether the yaw is relative to the source's.
    pub yaw_relative: bool,
    /// Whether the pitch is relative to the source's.
    pub pitch_relative: bool,
}

/// `minecraft:vec3`.
///
/// # Errors
/// A coordinate is missing or is not a number, or the line mixes world and local coordinates.
pub fn parse_vec3(reader: &mut Reader<'_>, auto_center: bool) -> Result<Value, SyntaxError> {
    let (x, y, z) = parse_three(reader, true, false)?;
    Ok(Value::Vec3(Vec3 {
        x,
        y,
        z,
        auto_center,
    }))
}

/// `minecraft:vec2`.
///
/// # Errors
/// A coordinate is missing or is not a number, or the line mixes world and local coordinates.
pub fn parse_vec2(reader: &mut Reader<'_>, auto_center: bool) -> Result<Value, SyntaxError> {
    let x = parse_coordinate(reader, true, false)?;
    reader.skip_whitespace();
    let z = parse_coordinate(reader, true, false)?;
    check_not_mixed(reader, &[x, z])?;
    Ok(Value::Vec2(Vec2 { x, z, auto_center }))
}

/// `minecraft:block_pos`.
///
/// # Errors
/// A coordinate is missing or is not an integer, or one of them is local, which a block position cannot be.
pub fn parse_block_pos(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let (x, y, z) = parse_three(reader, true, true)?;
    Ok(Value::BlockPos(BlockPos { x, y, z }))
}

/// `minecraft:column_pos`.
///
/// # Errors
/// A coordinate is missing or is not an integer, or one of them is local.
pub fn parse_column_pos(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let x = parse_coordinate(reader, true, true)?;
    reader.skip_whitespace();
    let z = parse_coordinate(reader, true, true)?;
    Ok(Value::ColumnPos(ColumnPos { x, z }))
}

/// `minecraft:rotation`.
///
/// # Errors
/// The yaw or the pitch is missing or is not a number.
pub fn parse_rotation(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let (yaw, yaw_relative) = parse_angle(reader)?;
    reader.skip_whitespace();
    if !reader.can_read() {
        return Err(reader.error(ErrorKind::Argument(
            "Incomplete (expected 2 coordinates)".to_owned(),
        )));
    }
    let (pitch, pitch_relative) = parse_angle(reader)?;
    Ok(Value::Rotation(Rotation {
        yaw,
        pitch,
        yaw_relative,
        pitch_relative,
    }))
}

/// Three coordinates, in the order the game reads them.
fn parse_three(
    reader: &mut Reader<'_>,
    allow_local: bool,
    integer: bool,
) -> Result<(Coordinate, Coordinate, Coordinate), SyntaxError> {
    let mut coordinates = Vec::with_capacity(3);
    for index in 0..3 {
        reader.skip_whitespace();
        if !reader.can_read() {
            return Err(reader.error(ErrorKind::Argument(
                "Incomplete (expected 3 coordinates)".to_owned(),
            )));
        }
        coordinates.push(parse_coordinate(reader, allow_local, integer)?);
        if index < 2 && !reader.can_read() {
            return Err(reader.error(ErrorKind::Argument(
                "Incomplete (expected 3 coordinates)".to_owned(),
            )));
        }
    }
    check_not_mixed(reader, &coordinates)?;
    Ok((coordinates[0], coordinates[1], coordinates[2]))
}

/// The game refuses a position that mixes `^` with world coordinates, because the two are measured in
/// different frames and there is no sensible way to add them.
fn check_not_mixed(reader: &Reader<'_>, coordinates: &[Coordinate]) -> Result<(), SyntaxError> {
    let local = coordinates
        .iter()
        .filter(|coordinate| coordinate.local)
        .count();
    if local != 0 && local != coordinates.len() {
        return Err(reader.error(ErrorKind::Argument(
            "Cannot mix world and local coordinates (everything must either use ^ or not)"
                .to_owned(),
        )));
    }
    Ok(())
}

/// One coordinate: `~`, `~5`, `^`, `^2.5` or a number.
///
/// # Errors
/// A local coordinate where none is allowed, or a value that is not a number.
fn parse_coordinate(
    reader: &mut Reader<'_>,
    allow_local: bool,
    integer: bool,
) -> Result<Coordinate, SyntaxError> {
    let mut relative = false;
    let mut local = false;
    match reader.peek() {
        Some('~') => {
            relative = true;
            reader.skip();
        }
        Some('^') => {
            if !allow_local {
                return Err(reader.error(ErrorKind::Argument(
                    "Cannot mix world and local coordinates (everything must either use ^ or not)"
                        .to_owned(),
                )));
            }
            local = true;
            reader.skip();
        }
        _ => {}
    }
    let value = if relative || local {
        // A bare prefix is zero, which is how `~ ~ ~` is written.
        match reader.peek() {
            Some(character) if is_number_start(character) => {
                if integer {
                    f64::from(reader.read_int()?)
                } else {
                    reader.read_double()?
                }
            }
            _ => 0.0,
        }
    } else if integer {
        f64::from(reader.read_int()?)
    } else {
        reader.read_double()?
    };
    Ok(Coordinate {
        value,
        relative,
        local,
    })
}

/// One angle of a rotation: a number, or `~` with an optional number after it.
fn parse_angle(reader: &mut Reader<'_>) -> Result<(f32, bool), SyntaxError> {
    let relative = reader.peek() == Some('~');
    if relative {
        reader.skip();
    }
    let value = match reader.peek() {
        Some(character) if is_number_start(character) => reader.read_float()?,
        Some(_) if relative => 0.0,
        _ => {
            return Err(reader.error(ErrorKind::ExpectedFloat));
        }
    };
    Ok((value, relative))
}

fn is_number_start(character: char) -> bool {
    character.is_ascii_digit() || matches!(character, '-' | '.' | '+')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_absolute_numbers_are_a_position() {
        let mut reader = Reader::new("10 64 -20");
        let Value::BlockPos(position) = parse_block_pos(&mut reader).unwrap() else {
            panic!("a block position");
        };
        assert_eq!(position.y, Coordinate::absolute(64.0));
        assert!(!position.x.relative);
    }

    #[test]
    fn a_bare_tilde_is_zero_relative() {
        let mut reader = Reader::new("~ ~5 ~");
        let Value::Vec3(position) = parse_vec3(&mut reader, false).unwrap() else {
            panic!("a vec3");
        };
        assert!(position.x.relative);
        assert_eq!(position.x.value, 0.0);
        assert_eq!(position.y.value, 5.0);
        assert_eq!(position.z.value, 0.0);
    }

    #[test]
    fn a_block_position_may_be_local() {
        let mut reader = Reader::new("^ ^ ^1");
        assert!(parse_vec3(&mut reader, false).is_ok());
        let mut reader = Reader::new("^ ^ ^1");
        assert!(parse_block_pos(&mut reader).is_ok());
    }

    #[test]
    fn a_position_that_mixes_frames_is_refused() {
        let mut reader = Reader::new("^ 1 2");
        let error = parse_vec3(&mut reader, false).unwrap_err();
        assert_eq!(
            error.message(),
            "Cannot mix world and local coordinates (everything must either use ^ or not)"
        );
    }

    #[test]
    fn a_block_position_takes_whole_numbers_only() {
        let mut reader = Reader::new("0 64 0.5");
        let error = parse_block_pos(&mut reader).unwrap_err();
        assert_eq!(error.message(), "Invalid integer '0.5'");
    }

    #[test]
    fn a_rotation_keeps_which_axis_was_relative() {
        let mut reader = Reader::new("~90 -45");
        let Value::Rotation(rotation) = parse_rotation(&mut reader).unwrap() else {
            panic!("a rotation");
        };
        assert_eq!(rotation.yaw, 90.0);
        assert!(rotation.yaw_relative);
        assert!(!rotation.pitch_relative);
    }

    #[test]
    fn a_missing_coordinate_says_how_many_were_expected() {
        let mut reader = Reader::new("10");
        assert_eq!(
            parse_vec3(&mut reader, false).unwrap_err().message(),
            "Incomplete (expected 3 coordinates)"
        );
        let mut reader = Reader::new("10");
        assert_eq!(
            parse_rotation(&mut reader).unwrap_err().message(),
            "Incomplete (expected 2 coordinates)"
        );
    }
}
