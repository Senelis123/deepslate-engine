//! What can go wrong reading the item reports and the recipes.

use std::fmt;

/// An item report or a recipe that cannot be read.
#[derive(Debug)]
pub enum ItemError {
    /// A file could not be read.
    Io {
        /// The file.
        path: String,
        /// Why it could not be read.
        source: std::io::Error,
    },
    /// A file was not JSON.
    Json {
        /// The file.
        path: String,
        /// The parser's message.
        message: String,
    },
    /// A file parsed but was not the report's shape.
    Shape {
        /// The file.
        path: String,
        /// What was wrong with it.
        message: String,
    },
    /// There is no item with that name.
    UnknownItem(String),
    /// A stack was asked for with a count the item does not allow.
    Stack {
        /// The item.
        item: String,
        /// What was asked for.
        message: String,
    },
}

impl fmt::Display for ItemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItemError::Io { path, source } => write!(f, "{path}: {source}"),
            ItemError::Json { path, message } | ItemError::Shape { path, message } => {
                write!(f, "{path}: {message}")
            }
            ItemError::UnknownItem(name) => write!(f, "no item named {name}"),
            ItemError::Stack { item, message } => write!(f, "{item}: {message}"),
        }
    }
}

impl std::error::Error for ItemError {}
