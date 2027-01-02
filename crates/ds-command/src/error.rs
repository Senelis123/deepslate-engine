//! The parse errors, in the game's own words.
//!
//! A command error is not just a message: it is a message, a cursor position in the input, and the input
//! itself, because the client underlines the input at that position. The wording matters as much as the
//! position - a player who mistypes a number is told "Invalid integer '1.5'", not "parse error" - so every
//! message here is the game's own, taken from the language file inside the server jar rather than from
//! memory, and `tests/oracle.rs` checks a corpus of them against the server's own output.
//!
//! The language file is the authority for the exact text, including the parts that are easy to get subtly
//! wrong: the game says "must not be more than", not "must not be greater than"; it quotes the offending
//! value in "Invalid integer '1.5'"; and the unknown-command message really does end with "See below for
//! error", which is part of the message and not something the console adds.

use crate::reader::Reader;

/// What went wrong, in the same cases the game distinguishes.
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorKind {
    /// Nothing in the tree matched, or the input stopped short of an executable node.
    UnknownCommand,
    /// A node matched but the next token did not parse.
    UnknownArgument,
    /// An argument parsed and the input continued without a space.
    ExpectedArgumentSeparator,
    /// Data after the point where the command was complete.
    TrailingData(String),
    /// An argument type threw something that is not a syntax error at all.
    ParseException(String),
    /// A quoted string was expected to start here.
    ExpectedStartOfQuote,
    /// A quoted string ran to the end of the input.
    ExpectedEndOfQuote,
    /// A backslash inside a quoted string was followed by something that is not escapable.
    InvalidEscape(char),
    /// A character or token was expected and something else was there.
    ExpectedSymbol(String),
    /// A boolean was expected.
    ExpectedBool,
    /// A boolean was written but is not one.
    InvalidBool(String),
    ExpectedInt,
    InvalidInt(String),
    ExpectedLong,
    InvalidLong(String),
    ExpectedDouble,
    InvalidDouble(String),
    ExpectedFloat,
    InvalidFloat(String),
    /// A number parsed but is below the argument's minimum.
    IntegerTooLow {
        min: i32,
        found: i32,
    },
    /// A number parsed but is above the argument's maximum.
    IntegerTooHigh {
        max: i32,
        found: i32,
    },
    LongTooLow {
        min: i64,
        found: i64,
    },
    LongTooHigh {
        max: i64,
        found: i64,
    },
    DoubleTooLow {
        min: f64,
        found: f64,
    },
    DoubleTooHigh {
        max: f64,
        found: f64,
    },
    FloatTooLow {
        min: f32,
        found: f32,
    },
    FloatTooHigh {
        max: f32,
        found: f32,
    },
    /// A literal was expected and a different word was there.
    LiteralIncorrect(String),
    /// An argument type that parses by its own rules rejected the token, with the game's message for it
    /// already rendered.
    Argument(String),
}

impl ErrorKind {
    /// The message the game shows, without the input or the cursor.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::UnknownCommand => "Unknown or incomplete command. See below for error".to_owned(),
            Self::UnknownArgument => "Incorrect argument for command".to_owned(),
            Self::ExpectedArgumentSeparator => {
                "Expected whitespace to end one argument, but found trailing data".to_owned()
            }
            Self::TrailingData(text) => format!("Trailing data found '{text}'"),
            Self::ParseException(reason) => format!("Could not parse command: {reason}"),
            Self::ExpectedStartOfQuote => "Expected quote to start a string".to_owned(),
            Self::ExpectedEndOfQuote => "Unclosed quoted string".to_owned(),
            Self::InvalidEscape(character) => {
                format!("Invalid escape sequence '\\{character}' in quoted string")
            }
            Self::ExpectedSymbol(symbol) => format!("Expected '{symbol}'"),
            Self::ExpectedBool => "Expected boolean".to_owned(),
            Self::InvalidBool(text) => {
                format!("Invalid boolean: expected 'true' or 'false' but found '{text}'")
            }
            Self::ExpectedInt => "Expected integer".to_owned(),
            Self::InvalidInt(text) => format!("Invalid integer '{text}'"),
            Self::ExpectedLong => "Expected long".to_owned(),
            Self::InvalidLong(text) => format!("Invalid long '{text}'"),
            Self::ExpectedDouble => "Expected double".to_owned(),
            Self::InvalidDouble(text) => format!("Invalid double '{text}'"),
            Self::ExpectedFloat => "Expected float".to_owned(),
            Self::InvalidFloat(text) => format!("Invalid float '{text}'"),
            Self::IntegerTooLow { min, found } => {
                format!("Integer must not be less than {min}: found {found}")
            }
            Self::IntegerTooHigh { max, found } => {
                format!("Integer must not be more than {max}: found {found}")
            }
            Self::LongTooLow { min, found } => {
                format!("Long must not be less than {min}: found {found}")
            }
            Self::LongTooHigh { max, found } => {
                format!("Long must not be more than {max}: found {found}")
            }
            Self::DoubleTooLow { min, found } => {
                format!("Double must not be less than {min}: found {found}")
            }
            Self::DoubleTooHigh { max, found } => {
                format!("Double must not be more than {max}: found {found}")
            }
            Self::FloatTooLow { min, found } => {
                format!("Float must not be less than {min}: found {found}")
            }
            Self::FloatTooHigh { max, found } => {
                format!("Float must not be more than {max}: found {found}")
            }
            Self::LiteralIncorrect(text) => format!("Expected literal {text}"),
            Self::Argument(reason) => reason.clone(),
        }
    }
}

/// A parse failure with the position the client underlines.
#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxError {
    kind: ErrorKind,
    cursor: usize,
    input: String,
}

impl SyntaxError {
    /// An error at the reader's current position.
    #[must_use]
    pub fn at(reader: &Reader<'_>, kind: ErrorKind) -> Self {
        Self {
            kind,
            cursor: reader.cursor(),
            input: reader.input().to_owned(),
        }
    }

    /// The same error moved to a cursor of the caller's choosing, for a failure that is only understood
    /// once the token has been read to its end.
    #[must_use]
    pub fn with_cursor(mut self, cursor: usize) -> Self {
        self.cursor = cursor;
        self
    }

    /// The message the game shows.
    #[must_use]
    pub fn message(&self) -> String {
        self.kind.message()
    }

    /// What went wrong.
    #[must_use]
    pub fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// Where the client puts the underline.
    #[must_use]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The command line this error is about.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} at position {}: {}",
            self.kind.message(),
            self.cursor,
            self.input
        )
    }
}

impl std::error::Error for SyntaxError {}
