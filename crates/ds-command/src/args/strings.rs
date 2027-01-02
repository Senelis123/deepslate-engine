//! The string arguments.
//!
//! Four types, and the difference between them is only where a token ends: a word stops at the first
//! character a word cannot hold, a quoted string runs to its closing quote and keeps the spaces, a greedy
//! string takes the rest of the line, and a message takes the rest of the line while still letting a
//! quoted run keep its own spaces and its own text.

use crate::args::{StringKind, Value};
use crate::error::SyntaxError;
use crate::reader::Reader;

/// One of the string arguments.
///
/// # Errors
/// A quoted string that does not close, or an escape the game does not allow.
pub fn parse_string(reader: &mut Reader<'_>, kind: StringKind) -> Result<Value, SyntaxError> {
    match kind {
        StringKind::Word => Ok(Value::Str(reader.read_unquoted_string().to_owned())),
        StringKind::Quoted => Ok(Value::Str(reader.read_quoted_string()?)),
        StringKind::Greedy => Ok(Value::Str(reader.read_remaining().to_owned())),
        StringKind::Message => Ok(parse_message(reader)),
    }
}

/// A chat message: the rest of the line, kept as the player typed it.
///
/// The message argument is the one string argument that does not police its own syntax: the game hands the
/// line on to the chat parser, which accepts an unterminated quote and an unknown escape as plain text. The
/// corpus shows it - `say "unclosed` and `say "a\qb"` both parse - so this does not reject them either.
///
fn parse_message(reader: &mut Reader<'_>) -> Value {
    Value::Str(reader.read_remaining().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_stops_at_a_slash() {
        let mut reader = Reader::new("minecraft:stone rest");
        assert_eq!(
            parse_string(&mut reader, StringKind::Word).unwrap(),
            Value::Str("minecraft".to_owned())
        );
    }

    #[test]
    fn a_quoted_string_keeps_its_spaces() {
        let mut reader = Reader::new("\"hello there\" rest");
        assert_eq!(
            parse_string(&mut reader, StringKind::Quoted).unwrap(),
            Value::Str("hello there".to_owned())
        );
        assert_eq!(reader.remaining(), " rest");
    }

    #[test]
    fn a_greedy_string_takes_everything_including_quotes() {
        let mut reader = Reader::new("a \"b c\" d");
        assert_eq!(
            parse_string(&mut reader, StringKind::Greedy).unwrap(),
            Value::Str("a \"b c\" d".to_owned())
        );
        assert!(!reader.can_read());
    }

    #[test]
    fn a_message_keeps_the_line_as_it_was_typed() {
        let mut reader = Reader::new("hello \"big world\" @a");
        assert_eq!(
            parse_string(&mut reader, StringKind::Message).unwrap(),
            Value::Str("hello \"big world\" @a".to_owned())
        );
    }

    #[test]
    fn a_message_does_not_judge_quotes_or_escapes() {
        for text in ["\"unclosed", "\"a\\qb\"", "plain words"] {
            let mut reader = Reader::new(text);
            assert_eq!(
                parse_string(&mut reader, StringKind::Message).unwrap(),
                Value::Str(text.to_owned())
            );
        }
    }
}
