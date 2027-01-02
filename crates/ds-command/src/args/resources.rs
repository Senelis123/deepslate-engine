//! The id arguments: resource locations, tags, colours and UUIDs.
//!
//! A resource location is the game's name for everything it can look up, so its syntax is the one every
//! data file and every command shares: a namespace, a colon, a path, lower case. Whether the id names
//! something that exists is not a parsing question - the registry answers that at execution - but whether
//! it is spelled the way the game spells ids is, and a player who types `Minecraft:Stone` is told so here
//! rather than at execution.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::reader::Reader;

/// Whether a character may appear in a resource location at all. The set is the game's: the colon and the
/// path characters, lower-case letters and digits, and nothing else.
#[must_use]
pub fn is_allowed_in_resource_location(character: char) -> bool {
    character.is_ascii_lowercase()
        || character.is_ascii_digit()
        || matches!(character, ':' | '/' | '.' | '-' | '_')
}

/// `minecraft:resource_location`, and the plain-id types.
///
/// # Errors
/// The token is not a valid resource location, or it is empty.
pub fn parse_resource_location(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    while let Some(character) = reader.peek() {
        if !is_allowed_in_resource_location(character) {
            break;
        }
        reader.skip();
    }
    let text = &reader.input()[start..reader.cursor()];
    if let Some(id) = canonical(text) {
        Ok(Value::ResourceLocation(id))
    } else {
        let mut error = reader.error(ErrorKind::Argument("Invalid ID".to_owned()));
        error = error.with_cursor(start);
        Err(error)
    }
}

/// `minecraft:resource_or_tag`: a resource location, optionally prefixed with `#`.
///
/// # Errors
/// The token is neither a valid resource location nor `#` followed by one.
pub fn parse_resource_or_tag(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let tagged = reader.peek() == Some('#');
    if tagged {
        reader.skip();
    }
    let value = parse_resource_location(reader)?;
    if !tagged {
        return Ok(value);
    }
    match value {
        Value::ResourceLocation(id) => Ok(Value::Str(format!("#{id}"))),
        other => Ok(other),
    }
    .map_err(|error: SyntaxError| error.with_cursor(start))
}

/// Fill in the namespace and reject anything the game would reject.
///
/// The game lower-cases the namespace-less form and requires the path to be non-empty; an upper-case
/// character never reaches here because the character scan stops before it, which is exactly what the game
/// does too: `Minecraft:Stone` parses as `minecraft` and leaves `:Stone` on the line, and the error the
/// player sees is about the trailing data, not about the case.
#[must_use]
pub fn canonical(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let (namespace, path) = match text.split_once(':') {
        Some((namespace, path)) => (namespace, path),
        None => ("minecraft", text),
    };
    if namespace.is_empty() || path.is_empty() {
        return None;
    }
    if namespace.contains(':') {
        return None;
    }
    if !namespace
        .chars()
        .all(|character| is_allowed_in_resource_location(character) && character != ':')
        || !path
            .chars()
            .all(|character| is_allowed_in_resource_location(character) && character != ':')
    {
        return None;
    }
    Some(format!("{namespace}:{path}"))
}

/// `minecraft:hex_color`: `#` and six hexadecimal digits.
///
/// # Errors
/// The `#` is missing, or the digits are not six hexadecimal digits.
pub fn parse_hex_color(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    if reader.peek() != Some('#') {
        return Err(reader.error(ErrorKind::Argument(
            "Invalid color, expected #rrggbb".to_owned(),
        )));
    }
    reader.skip();
    let mut value: u32 = 0;
    let mut digits = 0;
    while let Some(character) = reader.peek() {
        let Some(digit) = character.to_digit(16) else {
            break;
        };
        value = value * 16 + digit;
        digits += 1;
        reader.skip();
    }
    if digits != 6 {
        let mut error = reader.error(ErrorKind::Argument(
            "Invalid color, expected #rrggbb".to_owned(),
        ));
        error = error.with_cursor(start);
        return Err(error);
    }
    Ok(Value::HexColor(value))
}

/// `minecraft:uuid`: eight, four, four, four and twelve hexadecimal digits, separated by hyphens.
///
/// # Errors
/// The token is not a UUID in that form.
pub fn parse_uuid(reader: &mut Reader<'_>) -> Result<Value, SyntaxError> {
    let start = reader.cursor();
    let text = reader.read_unquoted_string();
    if let Some(value) = parse_uuid_text(text) {
        Ok(Value::Uuid(value))
    } else {
        let mut error = reader.error(ErrorKind::Argument("Invalid UUID".to_owned()));
        error = error.with_cursor(start);
        Err(error)
    }
}

/// Parse the hyphenated form, which is the only form the game's UUID argument accepts.
#[must_use]
pub fn parse_uuid_text(text: &str) -> Option<u128> {
    let groups: Vec<&str> = text.split('-').collect();
    if groups.len() != 5 {
        return None;
    }
    let lengths = [8, 4, 4, 4, 12];
    let mut digits = String::with_capacity(32);
    for (group, length) in groups.iter().zip(lengths) {
        if group.len() != length || !group.chars().all(|character| character.is_ascii_hexdigit()) {
            return None;
        }
        digits.push_str(group);
    }
    u128::from_str_radix(&digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_namespace_less_id_gets_the_default_namespace() {
        let mut reader = Reader::new("stone");
        assert_eq!(
            parse_resource_location(&mut reader).unwrap(),
            Value::ResourceLocation("minecraft:stone".to_owned())
        );
    }

    #[test]
    fn an_id_keeps_the_namespace_it_was_given() {
        let mut reader = Reader::new("mymod:block/thing");
        assert_eq!(
            parse_resource_location(&mut reader).unwrap(),
            Value::ResourceLocation("mymod:block/thing".to_owned())
        );
    }

    #[test]
    fn a_tag_is_an_id_with_a_hash_in_front() {
        let mut reader = Reader::new("#minecraft:logs");
        assert_eq!(
            parse_resource_or_tag(&mut reader).unwrap(),
            Value::Str("#minecraft:logs".to_owned())
        );
    }

    #[test]
    fn an_empty_path_is_not_an_id() {
        assert_eq!(canonical("minecraft:"), None);
        assert_eq!(canonical(":stone"), None);
        assert_eq!(canonical(""), None);
    }

    #[test]
    fn a_colour_needs_six_digits_and_the_hash() {
        let mut reader = Reader::new("#12ab34");
        assert_eq!(
            parse_hex_color(&mut reader).unwrap(),
            Value::HexColor(0x0012_ab34)
        );
        let mut reader = Reader::new("12ab34");
        assert!(parse_hex_color(&mut reader).is_err());
        let mut reader = Reader::new("#12ab3");
        assert!(parse_hex_color(&mut reader).is_err());
    }

    #[test]
    fn a_uuid_is_the_hyphenated_form_only() {
        assert_eq!(
            parse_uuid_text("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            Some(0x069a_79f4_44e9_4726_a5be_fca9_0e38_aaf5)
        );
        assert_eq!(parse_uuid_text("069a79f444e94726a5befca90e38aaf5"), None);
        assert_eq!(parse_uuid_text("not-a-uuid"), None);
    }
}
