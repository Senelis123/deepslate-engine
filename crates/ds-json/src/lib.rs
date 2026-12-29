//! A strict, small JSON parser.
//!
//! The engine reads the game's own data files: the reports the data generator writes and the worldgen data
//! pack, which is where the noise settings, the density functions and the surface rules live. Those files
//! are the specification for vanilla terrain, so reading them has to be exact rather than convenient: a
//! number parsed leniently, an escape decoded wrongly or a truncated file accepted would put a wrong
//! constant into the generator and the error would show up as terrain that is subtly not vanilla.
//!
//! Strictness here means the grammar from RFC 8259 and nothing more: no comments, no trailing commas, no
//! single quotes, no NaN, and every byte of the input has to be consumed. Depth is bounded so a malformed
//! file cannot exhaust the stack, and duplicate object keys keep the last value, which is what the game's
//! own reader does.

use std::collections::BTreeMap;

/// How deeply arrays and objects may nest.
pub const MAX_DEPTH: usize = 128;

/// A JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
}

impl Value {
    /// The value under a key, when this is an object that has one.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(map) => map.get(key),
            _ => None,
        }
    }

    /// The string, when this is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// The number, when this is one.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// The number as an integer, when it is one and it fits exactly.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Number(value)
                if value.fract() == 0.0 && value.abs() < 9.007_199_254_740_992e15 =>
            {
                Some(*value as i64)
            }
            _ => None,
        }
    }

    /// The boolean, when this is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The items, when this is an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The entries, when this is an object.
    #[must_use]
    pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Object(map) => Some(map),
            _ => None,
        }
    }
}

/// What went wrong, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    /// Byte offset into the input.
    pub offset: usize,
    pub kind: JsonErrorKind,
}

/// The kinds of failure the parser reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonErrorKind {
    /// The input ended in the middle of a value.
    UnexpectedEnd,
    /// A byte appeared where the grammar does not allow it.
    UnexpectedByte(u8),
    /// A number did not match the grammar.
    BadNumber,
    /// An escape sequence is not one of the eight JSON allows.
    BadEscape,
    /// A `\u` escape did not have four hex digits.
    BadUnicodeEscape,
    /// A `\u` escape held a surrogate with no partner, which cannot be a character.
    LoneSurrogate,
    /// A raw control character appeared inside a string.
    ControlInString,
    /// Something followed the top-level value.
    TrailingGarbage,
    /// The nesting limit was reached.
    TooDeep,
    /// An object key was not a string.
    ExpectedKey,
    /// An object key was not followed by a colon.
    ExpectedColon,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.kind {
            JsonErrorKind::UnexpectedEnd => "the input ended in the middle of a value",
            JsonErrorKind::UnexpectedByte(_) => "a byte that the grammar does not allow here",
            JsonErrorKind::BadNumber => "a number that does not match the grammar",
            JsonErrorKind::BadEscape => {
                "an escape sequence that is not one of the eight JSON allows"
            }
            JsonErrorKind::BadUnicodeEscape => "a \\u escape without four hex digits",
            JsonErrorKind::LoneSurrogate => "a surrogate half with no partner",
            JsonErrorKind::ControlInString => "a raw control character inside a string",
            JsonErrorKind::TrailingGarbage => "something after the top-level value",
            JsonErrorKind::TooDeep => "nesting past the depth limit",
            JsonErrorKind::ExpectedKey => "an object key that is not a string",
            JsonErrorKind::ExpectedColon => "an object key without a colon",
        };
        write!(f, "{what} at byte {}", self.offset)
    }
}

impl std::error::Error for JsonError {}

/// Parse a whole document.
pub fn parse(text: &str) -> Result<Value, JsonError> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        position: 0,
    };
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.position != parser.bytes.len() {
        return Err(parser.error(JsonErrorKind::TrailingGarbage));
    }
    Ok(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn error(&self, kind: JsonErrorKind) -> JsonError {
        JsonError {
            offset: self.position,
            kind,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn skip_space(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b' ' || byte == b'\t' || byte == b'\n' || byte == b'\r' {
                self.position += 1;
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), JsonError> {
        match self.peek() {
            Some(found) if found == byte => {
                self.position += 1;
                Ok(())
            }
            Some(_) => Err(self.error(JsonErrorKind::UnexpectedByte(byte))),
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, JsonError> {
        if depth > MAX_DEPTH {
            return Err(self.error(JsonErrorKind::TooDeep));
        }
        self.skip_space();
        match self.peek() {
            None => Err(self.error(JsonErrorKind::UnexpectedEnd)),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Value::String(self.string()?)),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.number(),
            Some(byte) => Err(self.error(JsonErrorKind::UnexpectedByte(byte))),
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, JsonError> {
        for (offset, expected) in word.bytes().enumerate() {
            let at = self.position + offset;
            match self.bytes.get(at) {
                Some(found) if *found == expected => {}
                Some(found) => {
                    return Err(JsonError {
                        offset: at,
                        kind: JsonErrorKind::UnexpectedByte(*found),
                    });
                }
                None => {
                    return Err(JsonError {
                        offset: at,
                        kind: JsonErrorKind::UnexpectedEnd,
                    });
                }
            }
        }
        self.position += word.len();
        Ok(value)
    }

    fn object(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.expect(b'{')?;
        let mut map = BTreeMap::new();
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return Err(self.error(JsonErrorKind::ExpectedKey));
            }
            let key = self.string()?;
            self.skip_space();
            self.expect(b':').map_err(|error| {
                if error.kind == JsonErrorKind::UnexpectedByte(b':') {
                    JsonError {
                        offset: error.offset,
                        kind: JsonErrorKind::ExpectedColon,
                    }
                } else {
                    error
                }
            })?;
            let value = self.value(depth + 1)?;
            map.insert(key, value);
            self.skip_space();
            match self.peek() {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b'}') => {
                    self.position += 1;
                    return Ok(Value::Object(map));
                }
                Some(_) => return Err(self.error(JsonErrorKind::UnexpectedByte(b','))),
                None => return Err(self.error(JsonErrorKind::UnexpectedEnd)),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_space();
        if self.peek() == Some(b']') {
            self.position += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_space();
            match self.peek() {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b']') => {
                    self.position += 1;
                    return Ok(Value::Array(items));
                }
                Some(_) => return Err(self.error(JsonErrorKind::UnexpectedByte(b','))),
                None => return Err(self.error(JsonErrorKind::UnexpectedEnd)),
            }
        }
    }

    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.position += 1;
            }
            Some(byte) if byte.is_ascii_digit() => {
                while matches!(self.peek(), Some(digit) if digit.is_ascii_digit()) {
                    self.position += 1;
                }
            }
            _ => return Err(self.error(JsonErrorKind::BadNumber)),
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if !matches!(self.peek(), Some(digit) if digit.is_ascii_digit()) {
                return Err(self.error(JsonErrorKind::BadNumber));
            }
            while matches!(self.peek(), Some(digit) if digit.is_ascii_digit()) {
                self.position += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.peek(), Some(digit) if digit.is_ascii_digit()) {
                return Err(self.error(JsonErrorKind::BadNumber));
            }
            while matches!(self.peek(), Some(digit) if digit.is_ascii_digit()) {
                self.position += 1;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.position])
            .map_err(|_| self.error(JsonErrorKind::BadNumber))?;
        text.parse::<f64>()
            .map(Value::Number)
            .map_err(|_| JsonError {
                offset: start,
                kind: JsonErrorKind::BadNumber,
            })
    }

    fn hex4(&mut self) -> Result<u16, JsonError> {
        let mut value = 0_u16;
        for _ in 0..4 {
            let digit = match self.peek() {
                Some(byte) => (byte as char).to_digit(16),
                None => return Err(self.error(JsonErrorKind::UnexpectedEnd)),
            };
            let Some(digit) = digit else {
                return Err(self.error(JsonErrorKind::BadUnicodeEscape));
            };
            value = value * 16 + digit as u16;
            self.position += 1;
        }
        Ok(value)
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(self.error(JsonErrorKind::UnexpectedEnd));
            };
            match byte {
                b'"' => {
                    self.position += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.position += 1;
                    let Some(escape) = self.peek() else {
                        return Err(self.error(JsonErrorKind::UnexpectedEnd));
                    };
                    self.position += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let high = self.hex4()?;
                            let code = if (0xd800..0xdc00).contains(&high) {
                                // A high surrogate has to be followed by its low half, or it is not a
                                // character at all: the two together are one code point above the BMP.
                                if self.peek() != Some(b'\\') {
                                    return Err(self.error(JsonErrorKind::LoneSurrogate));
                                }
                                self.position += 1;
                                if self.peek() != Some(b'u') {
                                    return Err(self.error(JsonErrorKind::LoneSurrogate));
                                }
                                self.position += 1;
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return Err(self.error(JsonErrorKind::LoneSurrogate));
                                }
                                let combined = 0x1_0000
                                    + (u32::from(high - 0xd800) << 10)
                                    + u32::from(low - 0xdc00);
                                char::from_u32(combined)
                                    .ok_or_else(|| self.error(JsonErrorKind::LoneSurrogate))?
                            } else if (0xdc00..0xe000).contains(&high) {
                                return Err(self.error(JsonErrorKind::LoneSurrogate));
                            } else {
                                char::from_u32(u32::from(high))
                                    .ok_or_else(|| self.error(JsonErrorKind::LoneSurrogate))?
                            };
                            out.push(code);
                        }
                        _ => return Err(self.error(JsonErrorKind::BadEscape)),
                    }
                }
                byte if byte < 0x20 => return Err(self.error(JsonErrorKind::ControlInString)),
                byte if byte < 0x80 => {
                    out.push(char::from(byte));
                    self.position += 1;
                }
                _ => {
                    // Multi-byte UTF-8 passes through as it is: the input is already a `&str`, so the
                    // bytes are known to be valid UTF-8 and the only question is where the character ends.
                    let rest = std::str::from_utf8(&self.bytes[self.position..])
                        .map_err(|_| self.error(JsonErrorKind::UnexpectedByte(byte)))?;
                    let character = rest
                        .chars()
                        .next()
                        .ok_or_else(|| self.error(JsonErrorKind::UnexpectedEnd))?;
                    out.push(character);
                    self.position += character.len_utf8();
                }
            }
        }
    }
}
