//! The character reader the parser walks.
//!
//! The reader is the part of the parser that decides where a token ends, so its rules are the command
//! syntax: which characters can appear in an unquoted word, which escapes a quoted string accepts, and
//! what happens when a number stops being a number. They are the game's rules, taken from its parser
//! rather than invented, because a token that ends one character early turns into a different error
//! message and a cursor in the wrong place.

use crate::error::{ErrorKind, SyntaxError};

/// A cursor into a command line.
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a> {
    input: &'a str,
    cursor: usize,
}

impl<'a> Reader<'a> {
    /// A reader at the start of `input`.
    #[must_use]
    pub fn new(input: &'a str) -> Self {
        Self { input, cursor: 0 }
    }

    /// The whole line, not just the part left.
    #[must_use]
    pub fn input(&self) -> &'a str {
        self.input
    }

    /// The cursor's byte offset. Every character the parser consumes is one byte, because the tokens it
    /// accepts are ASCII; a non-ASCII character can only appear inside a quoted string or a message, and
    /// those are returned whole.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Move the cursor, clamped to the line.
    pub fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor.min(self.input.len());
    }

    /// Whether anything is left.
    #[must_use]
    pub fn can_read(&self) -> bool {
        self.cursor < self.input.len()
    }

    /// What is left.
    #[must_use]
    pub fn remaining(&self) -> &'a str {
        &self.input[self.cursor..]
    }

    /// How many characters are left.
    #[must_use]
    pub fn remaining_length(&self) -> usize {
        self.remaining().chars().count()
    }

    /// The next character, without consuming it.
    #[must_use]
    pub fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    /// The character `offset` places ahead, without consuming anything.
    #[must_use]
    pub fn peek_at(&self, offset: usize) -> Option<char> {
        self.remaining().chars().nth(offset)
    }

    /// Consume one character.
    ///
    /// # Errors
    /// The input is exhausted.
    pub fn read(&mut self) -> Result<char, SyntaxError> {
        let Some(character) = self.peek() else {
            return Err(SyntaxError::at(
                self,
                ErrorKind::ExpectedSymbol("character".to_owned()),
            ));
        };
        self.cursor += character.len_utf8();
        Ok(character)
    }

    /// Consume one character if there is one.
    pub fn skip(&mut self) {
        if let Some(character) = self.peek() {
            self.cursor += character.len_utf8();
        }
    }

    /// Skip spaces. The game separates arguments with the space character alone; a tab is not a separator
    /// and ends up inside a token.
    pub fn skip_whitespace(&mut self) {
        while self.peek() == Some(' ') {
            self.skip();
        }
    }

    /// Consume everything that is left.
    pub fn read_remaining(&mut self) -> &'a str {
        let remaining = self.remaining();
        self.cursor = self.input.len();
        remaining
    }

    /// Consume characters up to the next space.
    pub fn read_unquoted_string(&mut self) -> &'a str {
        let start = self.cursor;
        while let Some(character) = self.peek() {
            if !is_allowed_in_unquoted_string(character) {
                break;
            }
            self.skip();
        }
        &self.input[start..self.cursor]
    }

    /// Read a quoted string, with the quotes consumed.
    ///
    /// # Errors
    /// The next character is not a quote, an escape is not one of the three the game allows, or the quote
    /// is never closed.
    pub fn read_quoted_string(&mut self) -> Result<String, SyntaxError> {
        if !self.can_read() {
            return Ok(String::new());
        }
        let Some(opening) = self.peek() else {
            return Ok(String::new());
        };
        if !is_quote(opening) {
            return Err(SyntaxError::at(self, ErrorKind::ExpectedStartOfQuote));
        }
        self.skip();
        let mut result = String::new();
        let mut escaped = false;
        while self.can_read() {
            let character = self.read()?;
            if escaped {
                if is_escapable(character) {
                    result.push(character);
                    escaped = false;
                } else {
                    let mut error = SyntaxError::at(self, ErrorKind::InvalidEscape(character));
                    error = error.with_cursor(self.cursor - character.len_utf8());
                    return Err(error);
                }
            } else if character == '\\' {
                escaped = true;
            } else if is_quote(character) {
                return Ok(result);
            } else {
                result.push(character);
            }
        }
        Err(SyntaxError::at(self, ErrorKind::ExpectedEndOfQuote))
    }

    /// Read a quoted string if the next character is a quote, an unquoted word otherwise.
    ///
    /// # Errors
    /// A quoted string that does not close or has a bad escape.
    pub fn read_string(&mut self) -> Result<String, SyntaxError> {
        match self.peek() {
            Some(character) if is_quote(character) => self.read_quoted_string(),
            _ => Ok(self.read_unquoted_string().to_owned()),
        }
    }

    /// Read `true` or `false`, in any case.
    ///
    /// # Errors
    /// The token is empty or is neither word.
    pub fn read_boolean(&mut self) -> Result<bool, SyntaxError> {
        let start = self.cursor;
        let value = self.read_string()?;
        if value.is_empty() {
            self.cursor = start;
            return Err(SyntaxError::at(self, ErrorKind::ExpectedBool));
        }
        if value.eq_ignore_ascii_case("true") {
            return Ok(true);
        }
        if value.eq_ignore_ascii_case("false") {
            return Ok(false);
        }
        self.cursor = start;
        Err(SyntaxError::at(self, ErrorKind::InvalidBool(value)))
    }

    /// Read an integer, stopping at the first character a number cannot contain.
    ///
    /// # Errors
    /// Nothing numeric is here, or the digits do not fit an `i32`.
    pub fn read_int(&mut self) -> Result<i32, SyntaxError> {
        let start = self.cursor;
        let number = self.read_number_token();
        if number.is_empty() {
            return Err(SyntaxError::at(self, ErrorKind::ExpectedInt));
        }
        if let Ok(value) = number.parse::<i32>() {
            Ok(value)
        } else {
            self.cursor = start;
            Err(SyntaxError::at(
                self,
                ErrorKind::InvalidInt(number.to_owned()),
            ))
        }
    }

    /// Read a long.
    ///
    /// # Errors
    /// Nothing numeric is here, or the digits do not fit an `i64`.
    pub fn read_long(&mut self) -> Result<i64, SyntaxError> {
        let start = self.cursor;
        let number = self.read_number_token();
        if number.is_empty() {
            return Err(SyntaxError::at(self, ErrorKind::ExpectedLong));
        }
        if let Ok(value) = number.parse::<i64>() {
            Ok(value)
        } else {
            self.cursor = start;
            Err(SyntaxError::at(
                self,
                ErrorKind::InvalidLong(number.to_owned()),
            ))
        }
    }

    /// Read a double.
    ///
    /// # Errors
    /// Nothing numeric is here, or the token is not a double the game's parser would accept.
    pub fn read_double(&mut self) -> Result<f64, SyntaxError> {
        let start = self.cursor;
        let number = self.read_number_token();
        if number.is_empty() {
            return Err(SyntaxError::at(self, ErrorKind::ExpectedDouble));
        }
        if let Some(value) = parse_double(number) {
            Ok(value)
        } else {
            self.cursor = start;
            Err(SyntaxError::at(
                self,
                ErrorKind::InvalidDouble(number.to_owned()),
            ))
        }
    }

    /// Read a float.
    ///
    /// # Errors
    /// Nothing numeric is here, or the token is not a float the game's parser would accept.
    pub fn read_float(&mut self) -> Result<f32, SyntaxError> {
        let start = self.cursor;
        let number = self.read_number_token();
        if number.is_empty() {
            return Err(SyntaxError::at(self, ErrorKind::ExpectedFloat));
        }
        if let Some(value) = parse_double(number) {
            Ok(value as f32)
        } else {
            self.cursor = start;
            Err(SyntaxError::at(
                self,
                ErrorKind::InvalidFloat(number.to_owned()),
            ))
        }
    }

    /// The run of characters a number may contain. The game does not decide here whether they form a
    /// number: it takes the whole run and hands it to the language's own parser, which is why `1.2.3` is
    /// one token that fails as a whole rather than `1.2` followed by `.3`.
    fn read_number_token(&mut self) -> &'a str {
        let start = self.cursor;
        while let Some(character) = self.peek() {
            if !is_allowed_in_number(character) {
                break;
            }
            self.skip();
        }
        &self.input[start..self.cursor]
    }

    /// An error at this position.
    #[must_use]
    pub fn error(&self, kind: ErrorKind) -> SyntaxError {
        SyntaxError::at(self, kind)
    }
}

/// The characters that may appear in an unquoted word: digits, ASCII letters, `_`, `-`, `.` and `+`.
#[must_use]
pub fn is_allowed_in_unquoted_string(character: char) -> bool {
    character.is_ascii_digit()
        || character.is_ascii_alphabetic()
        || matches!(character, '_' | '-' | '.' | '+')
}

/// The characters a number may contain, which is broader than what a number may be.
fn is_allowed_in_number(character: char) -> bool {
    character.is_ascii_digit() || matches!(character, '.' | '-')
}

fn is_quote(character: char) -> bool {
    matches!(character, '"' | '\'')
}

fn is_escapable(character: char) -> bool {
    matches!(character, '\\' | '"' | '\'')
}

/// The game's double syntax: optional sign, digits, optional fraction. There is no exponent, because the
/// reader that scans a number stops at `e` before the value is ever parsed - `1e3` is the number 1 followed
/// by the token `e3`, and the command fails on the trailing data. Rust's own parser would accept `inf` and
/// `NaN`, which the game's does not, so the shape is checked before the value is taken.
#[allow(clippy::cast_precision_loss)]
fn parse_double(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'-' || bytes[index] == b'+') {
        index += 1;
    }
    let digits_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let mut digits = index - digits_start;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        digits += index - fraction_start;
    }
    if digits == 0 {
        return None;
    }
    if index != bytes.len() {
        return None;
    }
    text.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_stops_at_the_first_character_a_word_cannot_hold() {
        let mut reader = Reader::new("foo/bar baz");
        assert_eq!(reader.read_unquoted_string(), "foo");
        assert_eq!(reader.peek(), Some('/'));
    }

    #[test]
    fn spaces_are_the_only_separator() {
        let mut reader = Reader::new("  a");
        reader.skip_whitespace();
        assert_eq!(reader.cursor(), 2);
        let mut tabbed = Reader::new("\ta");
        tabbed.skip_whitespace();
        assert_eq!(tabbed.cursor(), 0);
        assert_eq!(tabbed.read_unquoted_string(), "");
    }

    #[test]
    fn a_quoted_string_keeps_the_characters_inside_and_drops_the_quotes() {
        let mut reader = Reader::new("\"a b\" rest");
        assert_eq!(reader.read_quoted_string().unwrap(), "a b");
        assert_eq!(reader.remaining(), " rest");
    }

    #[test]
    fn the_three_escapes_are_the_only_ones() {
        let mut reader = Reader::new(r#""a\"b\\c\'d""#);
        assert_eq!(reader.read_quoted_string().unwrap(), "a\"b\\c'd");
        let mut bad = Reader::new(r#""a\nb""#);
        let error = bad.read_quoted_string().unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::InvalidEscape('n'));
        assert_eq!(error.cursor(), 3);
    }

    #[test]
    fn an_unclosed_quote_says_so() {
        let mut reader = Reader::new("\"abc");
        let error = reader.read_quoted_string().unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::ExpectedEndOfQuote);
    }

    #[test]
    fn a_number_token_is_taken_whole_and_then_judged() {
        let mut reader = Reader::new("1.2.3");
        let error = reader.read_double().unwrap_err();
        assert_eq!(*error.kind(), ErrorKind::InvalidDouble("1.2.3".to_owned()));
        assert_eq!(
            reader.cursor(),
            0,
            "a failed read leaves the cursor where it was"
        );
    }

    #[test]
    fn integers_overflow_the_way_the_game_does() {
        let mut reader = Reader::new("2147483648");
        assert_eq!(
            *reader.read_int().unwrap_err().kind(),
            ErrorKind::InvalidInt("2147483648".to_owned())
        );
        let mut negative = Reader::new("-7");
        assert_eq!(negative.read_int().unwrap(), -7);
    }

    #[test]
    fn booleans_are_case_insensitive_and_strict_about_the_words() {
        let mut reader = Reader::new("TRUE");
        assert!(reader.read_boolean().unwrap());
        let mut reader = Reader::new("tru");
        assert_eq!(
            *reader.read_boolean().unwrap_err().kind(),
            ErrorKind::InvalidBool("tru".to_owned())
        );
    }

    #[test]
    fn a_number_stops_before_an_exponent() {
        // The game has no exponent in a number token, so this is not an error here but trailing data one
        // character later, which is what the parser then reports.
        let mut reader = Reader::new("1e3");
        assert_eq!(reader.read_double().unwrap(), 1.0);
        assert_eq!(reader.remaining(), "e3");
    }

    #[test]
    fn doubles_take_the_shapes_the_game_accepts_and_no_others() {
        for (text, expected) in [("1", 1.0), ("-1.5", -1.5), ("0.5", 0.5), ("-.25", -0.25)] {
            let mut reader = Reader::new(text);
            assert!(
                (reader.read_double().unwrap() - expected).abs() < 1e-12,
                "{text}"
            );
        }
        for text in ["NaN", "inf", ".", "-"] {
            let mut reader = Reader::new(text);
            assert!(
                reader.read_double().is_err(),
                "{text} should not parse as a double"
            );
        }
    }
}
